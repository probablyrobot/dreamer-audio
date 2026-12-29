//! Asking an image model for a picture: who can be asked, which models
//! and sizes each takes, what is sent and how the answer is read.
//!
//! Nothing here asks anybody anything: this module makes the bodies of
//! the requests and reads the bodies of the answers, as each provider's
//! documentation gives them (`docs/enclosures.md` says which pages, and
//! when they were read). A model, a size or a status that is not in
//! those pages is not here.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::enclosure::art::{LEAST_PPI, PRINT_PPI};

/// Who makes pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    OpenAi,
    Bfl,
}

impl Provider {
    pub const ALL: [Self; 2] = [Self::OpenAi, Self::Bfl];

    pub fn name(self) -> &'static str {
        match self {
            Self::OpenAi => "openai",
            Self::Bfl => "bfl",
        }
    }

    /// As it is said to a person.
    pub fn said(self) -> &'static str {
        match self {
            Self::OpenAi => "OpenAI",
            Self::Bfl => "Black Forest Labs",
        }
    }

    /// The variable of the environment that holds its key.
    pub fn variable(self) -> &'static str {
        match self {
            Self::OpenAi => "OPENAI_API_KEY",
            Self::Bfl => "BFL_API_KEY",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|provider| provider.name() == name)
    }

    /// The model that is asked while the settings name none.
    pub fn usual(self) -> &'static str {
        match self {
            Self::OpenAi => "gpt-image-2.6-flare",
            Self::Bfl => "flux-3.1-image",
        }
    }
}

/// What a model takes for a picture's size, as its documentation has
/// it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    /// The fewest and the most pixels in all.
    pub least: u64,
    pub most: u64,
    /// The shortest and the longest a side may be.
    pub side: [u32; 2],
    /// What each side is a multiple of.
    pub step: u32,
    /// How many times longer one side may be than the other.
    pub widest: f64,
}

/// A model that can be asked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Model {
    pub provider: Provider,
    pub name: &'static str,
    pub about: &'static str,
    pub limits: Limits,
    /// The most pixels with a reference picture beside the prompt,
    /// where that is fewer.
    pub most_with_reference: Option<u64>,
}

/// OpenAI's GPT Image 2.5 and 2.6: "Both edges must be multiples of 16
/// and at most 3840 pixels. The aspect ratio must be between 1:3 and
/// 3:1, with 655,360 to 8,294,400 pixels in total."
const GPT_IMAGE: Limits = Limits {
    least: 655_360,
    most: 8_294_400,
    side: [16, 3840],
    step: 16,
    widest: 3.0,
};

/// The models, the usual one of each provider first. Each is in its
/// provider's reference as read on the day `docs/enclosures.md` names.
pub const MODELS: [Model; 6] = [
    Model {
        provider: Provider::OpenAi,
        name: "gpt-image-2.6-flare",
        about: "GPT Image 2.6 Flare: for quick iterations",
        limits: GPT_IMAGE,
        most_with_reference: None,
    },
    Model {
        provider: Provider::OpenAi,
        name: "gpt-image-2.6-sunburst",
        about: "GPT Image 2.6 Sunburst: for fine detail",
        limits: GPT_IMAGE,
        most_with_reference: None,
    },
    Model {
        provider: Provider::OpenAi,
        name: "gpt-image-2.5-flare",
        about: "GPT Image 2.5 Flare",
        limits: GPT_IMAGE,
        most_with_reference: None,
    },
    Model {
        provider: Provider::OpenAi,
        name: "gpt-image-2.5-sunburst",
        about: "GPT Image 2.5 Sunburst",
        limits: GPT_IMAGE,
        most_with_reference: None,
    },
    // "width x height: 250000 to 16822272 pixels, aspect ratio within
    // 8:1", "min side 177 px", "no divisible-by-16 rule". No longest
    // side is stated: the one here follows from the other two.
    Model {
        provider: Provider::Bfl,
        name: "flux-3.1-image",
        about: "FLUX 3.1 Image, in its quality mode",
        limits: Limits {
            least: 250_000,
            most: 16_822_272,
            side: [177, 11_600],
            step: 1,
            widest: 8.0,
        },
        most_with_reference: None,
    },
    // "Exact output width in pixels, [256, 6256]", "width x height at
    // most 16822272 pixels, and at most 4194304 with reference images".
    Model {
        provider: Provider::Bfl,
        name: "flux-3-image",
        about: "FLUX 3 Image",
        limits: Limits {
            least: 65_536,
            most: 16_822_272,
            side: [256, 6256],
            step: 1,
            widest: 24.0,
        },
        most_with_reference: Some(4_194_304),
    },
];

/// A provider's model by its name, or why not. With no name, the usual
/// one.
pub fn model(provider: Provider, name: Option<&str>) -> Result<&'static Model, String> {
    let name = name.unwrap_or(provider.usual());
    MODELS
        .iter()
        .find(|model| model.provider == provider && model.name == name)
        .ok_or_else(|| {
            format!(
                "`{name}` is no model of {} that is asked here; there are: {}",
                provider.said(),
                MODELS
                    .iter()
                    .filter(|model| model.provider == provider)
                    .map(|model| model.name)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
}

/// The fewest and the most pixels to an inch that can be asked for.
pub const PPI: [f64; 2] = [50.0, 600.0];
/// How many pictures one request may ask of one provider: ours.
pub const MOST_AT_ONCE: u32 = 4;

/// The size a picture is asked for at, and what it comes to.
#[derive(Debug, Clone, PartialEq)]
pub struct Sized {
    pub pixels: [u32; 2],
    /// Pixels to an inch once it is laid over what it is for, made as
    /// large as covers it.
    pub ppi: f64,
    /// What there is to say of it: that the model makes no more, that
    /// the check will find it too coarse.
    pub notes: Vec<String>,
}

/// The size to ask a model for, for something `across` by `down`
/// micrometres that is to come to `wanted` pixels to an inch: its
/// proportions as nearly as the model's rules allow, and as many pixels
/// as that takes, or as many as the model makes. The rule is ours.
pub fn sized(model: &Model, [across, down]: [i32; 2], wanted: f64, reference: bool) -> Sized {
    let limits = model.limits;
    let most = if reference {
        model.most_with_reference.unwrap_or(limits.most)
    } else {
        limits.most
    } as f64;
    let inches = [f64::from(across.max(1)), f64::from(down.max(1))].map(|um| um / 25_400.0);
    let mut notes = Vec::new();
    // The proportions, no longer one way than the model takes: what is
    // then too much of the other way is cut off when it is laid on.
    let mut ratio = inches[0] / inches[1];
    if ratio > limits.widest || ratio < 1.0 / limits.widest {
        ratio = ratio.clamp(1.0 / limits.widest, limits.widest);
        notes.push(format!(
            "{} makes nothing longer than {} to 1: the picture is made wider than what it is \
             for, and cut at its edges",
            model.name, limits.widest
        ));
    }
    // As large as covers it at the pixels wanted.
    let mut wide = (inches[0] * wanted).max(inches[1] * wanted * ratio);
    let mut high = wide / ratio;
    let area = wide * high;
    if area > most {
        let by = (most / area).sqrt();
        (wide, high) = (wide * by, high * by);
    }
    let longest = wide.max(high);
    if longest > f64::from(limits.side[1]) {
        let by = f64::from(limits.side[1]) / longest;
        (wide, high) = (wide * by, high * by);
    }
    let area = wide * high;
    if area < limits.least as f64 {
        let by = (limits.least as f64 / area).sqrt();
        (wide, high) = (wide * by, high * by);
    }
    let shortest = wide.min(high);
    if shortest < f64::from(limits.side[0]) {
        let by = f64::from(limits.side[0]) / shortest;
        (wide, high) = (wide * by, high * by);
    }
    let step = limits.step.max(1);
    let whole = |side: f64| -> u32 {
        // Up, so that it comes to no fewer than was wanted.
        let steps = (side / f64::from(step) - 1e-6).ceil().max(1.0) as u32;
        (steps * step).clamp(
            limits.side[0].div_ceil(step) * step,
            limits.side[1] / step * step,
        )
    };
    let mut pixels = [whole(wide), whole(high)];
    // Rounding may have gone over an end: a step back on the longer
    // side, or on.
    let longer = usize::from(pixels[1] > pixels[0]);
    while u64::from(pixels[0]) * u64::from(pixels[1]) > most as u64 && pixels[longer] > step {
        pixels[longer] -= step;
    }
    while u64::from(pixels[0]) * u64::from(pixels[1]) < limits.least {
        pixels[longer] += step;
    }
    let ppi = (f64::from(pixels[0]) / inches[0]).min(f64::from(pixels[1]) / inches[1]);
    if ppi < wanted * 0.98 {
        notes.push(format!(
            "{} makes no more than this: it comes to {ppi:.0} pixels to an inch and not the \
             {wanted:.0} asked",
            model.name
        ));
    }
    if ppi < LEAST_PPI {
        notes.push(format!(
            "under {LEAST_PPI:.0} pixels to an inch its pixels would show: the check says so \
             of a picture that is chosen. A picture for part of the panel, or a model that \
             makes more, comes out finer"
        ));
    } else if ppi < PRINT_PPI {
        notes.push(format!(
            "under the {PRINT_PPI:.0} pixels to an inch a print is taken to want"
        ));
    }
    Sized { pixels, ppi, notes }
}

/// Where Black Forest Labs is asked: everywhere, or in one region.
pub const BFL_REGIONS: [(&str, &str); 3] = [
    ("global", "https://api.bfl.ai"),
    ("eu", "https://api.eu.bfl.ai"),
    ("us", "https://api.us.bfl.ai"),
];

/// The address of a region of Black Forest Labs, or why not. Its
/// integration guide says FLUX 3.1 is not yet hosted in the EU.
pub fn bfl_base(region: Option<&str>, model: &Model) -> Result<&'static str, String> {
    let region = region.unwrap_or("global");
    let (_, base) = BFL_REGIONS
        .iter()
        .find(|(name, _)| *name == region)
        .ok_or_else(|| {
            format!("`{region}` is no region of Black Forest Labs: it is global, eu or us")
        })?;
    if region == "eu" && model.name == "flux-3.1-image" {
        return Err(
            "Black Forest Labs does not host flux-3.1-image in the EU yet, as its integration \
             guide says: ask flux-3-image there, or set the region to global or us"
                .to_owned(),
        );
    }
    Ok(base)
}

/// The longest prompt that is sent, in characters. OpenAI takes 32000;
/// what is kept with a candidate is the limit here.
pub const LONGEST_PROMPT: usize = crate::enclosure::candidate::PROMPT_MOST;

/// Why a prompt cannot be sent, if it cannot.
pub fn prompt_problem(prompt: &str) -> Option<String> {
    if prompt.trim().is_empty() {
        return Some("there is nothing to ask for: the prompt is empty".to_owned());
    }
    if prompt.chars().count() > LONGEST_PROMPT {
        return Some(format!(
            "the prompt is over {LONGEST_PROMPT} characters, the most that is kept with a \
             candidate"
        ));
    }
    if prompt.chars().any(|c| c.is_control() && c != '\n') {
        return Some("the prompt holds a character that is no text".to_owned());
    }
    None
}

/// The most pixels a picture is asked for as a PNG. A larger one is
/// asked for as a JPEG, which stays a file a project can keep: ours.
pub const PNG_MOST: u64 = 4_194_304;

/// The form a picture of so many pixels is asked for in.
pub fn format_of(pixels: [u32; 2]) -> &'static str {
    if u64::from(pixels[0]) * u64::from(pixels[1]) <= PNG_MOST {
        "png"
    } else {
        "jpeg"
    }
}

/// A reference picture as it goes beside a prompt: what it is (`png`,
/// `jpeg`) and its bytes in base64.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    pub kind: &'static str,
    pub base64: String,
}

/// OpenAI's request: the path, and the body. `POST /v1/images/generations`
/// from a prompt; with a reference picture `POST /v1/images/edits`, the
/// picture as a base64 data URL in `images`.
pub fn openai_request(
    model: &Model,
    prompt: &str,
    pixels: [u32; 2],
    count: u32,
    reference: Option<&Reference>,
) -> (&'static str, Value) {
    let mut body = json!({
        "model": model.name,
        "prompt": prompt,
        "n": count,
        "size": format!("{}x{}", pixels[0], pixels[1]),
        "output_format": format_of(pixels),
    });
    match reference {
        None => ("/v1/images/generations", body),
        Some(reference) => {
            body["images"] = json!([{
                "image_url": format!("data:image/{};base64,{}", reference.kind, reference.base64),
            }]);
            ("/v1/images/edits", body)
        }
    }
}

/// The pictures of OpenAI's answer, each in base64 as it came.
pub fn openai_made(answer: &Value) -> Result<Vec<&str>, String> {
    let made: Vec<&str> = answer["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|one| one["b64_json"].as_str())
        .collect();
    if made.is_empty() {
        return Err(
            "OpenAI's answer is not in the form that is read here: it has no `data[].b64_json`"
                .to_owned(),
        );
    }
    Ok(made)
}

/// Black Forest Labs' request for one picture: the path, and the body.
/// Nothing is looked up on the web for it (`grounding` off).
pub fn bfl_request(
    model: &Model,
    prompt: &str,
    pixels: [u32; 2],
    reference: Option<&Reference>,
) -> (String, Value) {
    let mut body = json!({
        "prompt": prompt,
        "width": pixels[0],
        "height": pixels[1],
    });
    if model.name == "flux-3.1-image" {
        body["grounding"] = json!("off");
        body["output_format"] = json!(format_of(pixels));
    } else {
        body["grounding"] = json!(false);
    }
    if let Some(reference) = reference {
        body["images"] = json!([reference.base64]);
    }
    (format!("/v1/{}", model.name), body)
}

/// Where a task of Black Forest Labs is asked after: the `polling_url`
/// of its answer to a request.
pub fn bfl_submitted(answer: &Value) -> Result<&str, String> {
    answer["polling_url"].as_str().ok_or_else(|| {
        "Black Forest Labs' answer is not in the form that is read here: it has no \
         `polling_url`"
            .to_owned()
    })
}

/// How a task of Black Forest Labs stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Task {
    /// `Pending`, `Reasoning`, `Generating`: ask again.
    Going,
    /// `Ready`: where the picture is, for a while.
    Ready(String),
    /// It will make no picture: why, and what to do.
    Failed(String),
}

/// Reads what Black Forest Labs says of a task.
pub fn bfl_task(answer: &Value) -> Task {
    let status = answer["status"].as_str().unwrap_or_default();
    let reasons = || -> String {
        let listed: Vec<&str> = answer["details"]["Moderation Reasons"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        if listed.is_empty() {
            String::new()
        } else {
            format!(" ({})", line(&listed.join(", "), 200))
        }
    };
    match status {
        "Pending" | "Reasoning" | "Generating" => Task::Going,
        "Ready" => match answer["result"]["sample"].as_str() {
            Some(sample) => Task::Ready(sample.to_owned()),
            None => Task::Failed(
                "Black Forest Labs says the picture is ready and does not say where \
                 (`result.sample`): that is not the form read here"
                    .to_owned(),
            ),
        },
        "Request Moderated" => Task::Failed(format!(
            "Black Forest Labs refused the request: \"Request Moderated\"{}. Its moderation \
             flagged the prompt or the reference picture: change the words; asking again \
             unchanged fails again",
            reasons()
        )),
        "Content Moderated" => Task::Failed(format!(
            "Black Forest Labs withheld the picture it made: \"Content Moderated\"{}. Change \
             the prompt and ask again",
            reasons()
        )),
        "Task not found" => Task::Failed(
            "Black Forest Labs no longer knows the task: \"Task not found\". Ask again".to_owned(),
        ),
        "Error" | "Failed" => Task::Failed(format!(
            "Black Forest Labs failed to make the picture: \"{status}\"{}. Ask again; if it \
             fails the same way, change the request",
            answer["details"]
                .as_object()
                .map(|details| format!(
                    " ({})",
                    line(&Value::Object(details.clone()).to_string(), 300)
                ))
                .unwrap_or_default()
        )),
        other => Task::Failed(format!(
            "Black Forest Labs answered with a status that is not read here: \"{}\"",
            line(other, 60)
        )),
    }
}

/// Whether an address Black Forest Labs gave may be asked: `https` on a
/// host of `bfl.ai`, or on the stand-in a test put in its place.
pub fn bfl_address(address: &str, base: &str) -> bool {
    if address.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    if !base.starts_with("https://") {
        // A stand-in on this computer: only itself.
        return address
            .strip_prefix(base)
            .is_some_and(|rest| rest.starts_with('/'));
    }
    let Some(rest) = address.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    !host.contains('@') && !host.contains(':') && (host == "bfl.ai" || host.ends_with(".bfl.ai"))
}

/// One line of at most so many characters, with what is not text left
/// out.
fn line(text: &str, most: usize) -> String {
    let one: String = text
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control())
        .collect();
    let one = one
        .split(' ')
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if one.chars().count() <= most {
        one
    } else {
        let cut: String = one.chars().take(most).collect();
        format!("{cut}...")
    }
}

/// What a provider said when it refused, in its own words, with what to
/// do about it.
pub fn refusal(provider: Provider, status: u16, body: &Value) -> String {
    let error = &body["error"];
    // OpenAI: `error.message`, `error.code`, `error.type`. Black Forest
    // Labs: `detail`, a text or a list of what is wrong with which field.
    let mut said = [&error["message"], &body["detail"], &body["message"], error]
        .into_iter()
        .find_map(Value::as_str)
        .map(|said| line(said, 400))
        .unwrap_or_default();
    if said.is_empty()
        && let Some(listed) = body["detail"].as_array()
    {
        said = line(
            &listed
                .iter()
                .map(|one| {
                    let field = one["loc"]
                        .as_array()
                        .and_then(|loc| loc.last())
                        .map(|last| last.to_string().replace('"', ""))
                        .unwrap_or_default();
                    format!("{field}: {}", one["msg"].as_str().unwrap_or_default())
                })
                .collect::<Vec<_>>()
                .join("; "),
            400,
        );
    }
    let code = error["code"].as_str().unwrap_or_default();
    let name = provider.said();
    let variable = provider.variable();
    let moderation = || {
        let details = &error["moderation_details"];
        let stage = details["moderation_stage"].as_str().unwrap_or_default();
        let categories: Vec<&str> = details["categories"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let mut more = String::new();
        if !stage.is_empty() {
            more.push_str(&format!(", at the {}", line(stage, 20)));
        }
        if !categories.is_empty() {
            more.push_str(&format!(", for {}", line(&categories.join(", "), 120)));
        }
        more
    };
    let why = match (status, code) {
        (_, "moderation_blocked") => format!(
            "its moderation blocked the request{}: change the prompt or the reference \
             picture; asking again unchanged fails again",
            moderation()
        ),
        (401, _) => format!("its key was not accepted: check {variable}"),
        (402, _) | (_, "credit_balance_exhausted" | "insufficient_quota") => {
            "the account has no credit left: add credit with the provider".to_owned()
        }
        (403, _) => format!(
            "it does not allow this with the key in {variable}{}",
            if provider == Provider::OpenAi {
                ": its image models may need the organization to be verified first, in its \
                 developer console"
            } else {
                ""
            }
        ),
        (404, _) => "it does not know the model or the address: check the model in the \
                     settings"
            .to_owned(),
        (400 | 422, _) => "it did not take the request".to_owned(),
        (429, _) => "a limit was reached: wait and ask again, or see the limits of the key \
                     with the provider"
            .to_owned(),
        (500..=599, _) => "it is failing or overloaded: ask again later".to_owned(),
        _ => "it refused".to_owned(),
    };
    if said.is_empty() {
        format!("{name} answered {status}: {why}")
    } else {
        format!("{name} answered {status}: {why}. In its words: \"{said}\"")
    }
}

/// What goes where when a provider is asked, as it is said before a
/// request and with every answer.
pub fn told(provider: Provider, model: &Model, base: &str, reference: Option<&str>) -> String {
    format!(
        "what goes to {} ({}), with the key from {}: the prompt{}, the model's name ({}) and \
         the size asked for. Nothing else of the project goes with it, and the provider \
         charges the key's account for each picture",
        provider.said(),
        base.trim_start_matches("https://"),
        provider.variable(),
        match reference {
            Some(name) => format!(" and the picture {name}"),
            None => String::new(),
        },
        model.name
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(provider: Provider) -> &'static Model {
        model(provider, None).unwrap()
    }

    /// The size asked for keeps the proportions of what it is for and
    /// each model's rules, and comes to the pixels wanted where the
    /// model makes that many.
    #[test]
    fn a_size_follows_what_it_is_for_and_the_models_rules() {
        // Drawn from nothing of ours: a face 87 by 143 mm.
        let face = [87_000, 143_000];
        for model in &MODELS {
            for wanted in [50.0, 150.0, 300.0, 600.0] {
                for size in [face, [430_000, 60_000], [30_000, 30_000], [20_000, 400_000]] {
                    let sized = sized(model, size, wanted, false);
                    let [w, h] = sized.pixels;
                    let all = u64::from(w) * u64::from(h);
                    let limits = model.limits;
                    assert!(
                        (limits.least..=limits.most).contains(&all),
                        "{}: {w}x{h} for {size:?} at {wanted}",
                        model.name
                    );
                    assert!(w % limits.step == 0 && h % limits.step == 0);
                    for side in [w, h] {
                        assert!((limits.side[0]..=limits.side[1]).contains(&side));
                    }
                    let ratio = f64::from(w.max(h)) / f64::from(w.min(h));
                    assert!(ratio <= limits.widest * 1.02, "{}: {w}x{h}", model.name);
                    // Never more than a step's worth over what was
                    // wanted, unless the model's least asks for it.
                    let inches = size.map(|um| f64::from(um) / 25_400.0);
                    let covers = (f64::from(w) / inches[0]).min(f64::from(h) / inches[1]);
                    assert!((covers - sized.ppi).abs() < 1e-6);
                }
            }
        }
        // A face of 87 by 143 mm at 300 to an inch is 1028 by 1689
        // pixels, which Black Forest Labs takes as it is and OpenAI in
        // multiples of 16, the next one up.
        let openai = sized(of(Provider::OpenAi), face, 300.0, false);
        assert_eq!(openai.pixels, [1040, 1696]);
        assert!(openai.notes.is_empty(), "{:?}", openai.notes);
        let bfl = sized(of(Provider::Bfl), face, 300.0, false);
        assert_eq!(bfl.pixels, [1028, 1689]);
        // A long front panel is more than OpenAI makes at that many,
        // and it is said; under 150 the check's fault is foretold.
        let long = sized(of(Provider::OpenAi), [430_000, 60_000], 300.0, false);
        assert_eq!(long.pixels, [3840, 1280]);
        assert!(long.notes.iter().any(|note| note.contains("3 to 1")));
        let coarse = sized(of(Provider::OpenAi), [900_000, 600_000], 300.0, false);
        assert!(coarse.ppi < LEAST_PPI);
        assert!(coarse.notes.iter().any(|note| note.contains("would show")));
        // With a reference FLUX 3 makes fewer.
        let flux3 = model(Provider::Bfl, Some("flux-3-image")).unwrap();
        let with = sized(flux3, [430_000, 300_000], 300.0, true);
        assert!(u64::from(with.pixels[0]) * u64::from(with.pixels[1]) <= 4_194_304);
    }

    #[test]
    fn a_model_is_one_of_its_provider() {
        assert_eq!(of(Provider::OpenAi).name, "gpt-image-2.6-flare");
        assert_eq!(of(Provider::Bfl).name, "flux-3.1-image");
        let problem = model(Provider::Bfl, Some("gpt-image-2.6-flare")).unwrap_err();
        assert!(
            problem.contains("flux-3.1-image, flux-3-image"),
            "{problem}"
        );
        assert!(bfl_base(Some("eu"), of(Provider::Bfl)).is_err());
        assert_eq!(
            bfl_base(
                Some("eu"),
                model(Provider::Bfl, Some("flux-3-image")).unwrap()
            ),
            Ok("https://api.eu.bfl.ai")
        );
        assert!(bfl_base(Some("moon"), of(Provider::Bfl)).is_err());
    }

    #[test]
    fn the_requests_are_as_the_documentation_has_them() {
        let (path, body) = openai_request(of(Provider::OpenAi), "a heron", [1024, 1696], 2, None);
        assert_eq!(path, "/v1/images/generations");
        assert_eq!(
            body,
            json!({ "model": "gpt-image-2.6-flare", "prompt": "a heron", "n": 2,
                "size": "1024x1696", "output_format": "png" })
        );
        let like = Reference {
            kind: "png",
            base64: "AAAA".to_owned(),
        };
        let (path, body) = openai_request(
            of(Provider::OpenAi),
            "a heron",
            [1024, 1024],
            1,
            Some(&like),
        );
        assert_eq!(path, "/v1/images/edits");
        assert_eq!(body["images"][0]["image_url"], "data:image/png;base64,AAAA");
        let (path, body) = bfl_request(of(Provider::Bfl), "a heron", [1028, 1689], Some(&like));
        assert_eq!(path, "/v1/flux-3.1-image");
        assert_eq!(
            body,
            json!({ "prompt": "a heron", "width": 1028, "height": 1689, "grounding": "off",
                "output_format": "png", "images": ["AAAA"] })
        );
        let flux3 = model(Provider::Bfl, Some("flux-3-image")).unwrap();
        let (path, body) = bfl_request(flux3, "a heron", [512, 512], None);
        assert_eq!(path, "/v1/flux-3-image");
        assert_eq!(
            body,
            json!({ "prompt": "a heron", "width": 512, "height": 512, "grounding": false })
        );
    }

    #[test]
    fn a_task_is_read_by_its_status() {
        assert_eq!(bfl_task(&json!({ "status": "Pending" })), Task::Going);
        assert_eq!(bfl_task(&json!({ "status": "Generating" })), Task::Going);
        assert_eq!(
            bfl_task(&json!({ "status": "Ready", "result": { "sample": "https://x" } })),
            Task::Ready("https://x".to_owned())
        );
        let Task::Failed(why) = bfl_task(&json!({
            "status": "Request Moderated",
            "details": { "Moderation Reasons": ["Violence"] }
        })) else {
            panic!("a moderated request is a failure");
        };
        assert!(
            why.contains("Request Moderated") && why.contains("Violence"),
            "{why}"
        );
        assert!(why.contains("change the words"));
        assert!(matches!(
            bfl_task(&json!({ "status": "Ready" })),
            Task::Failed(_)
        ));
        assert!(matches!(bfl_task(&json!({})), Task::Failed(_)));
    }

    /// Only an address of Black Forest Labs is asked with what it gave,
    /// and a stand-in only itself.
    #[test]
    fn an_address_from_an_answer_is_asked_only_if_it_is_the_providers() {
        let real = "https://api.bfl.ai";
        for fine in [
            "https://api.us1.bfl.ai/v1/get_result?id=1",
            "https://delivery-eu4.bfl.ai/results/a.png?sig=1",
            "https://bfl.ai/x",
        ] {
            assert!(bfl_address(fine, real), "{fine}");
        }
        for refused in [
            "http://api.bfl.ai/v1/get_result?id=1",
            "https://bfl.ai.example.com/x",
            "https://example.com/?x=.bfl.ai",
            "https://user@evil.example/.bfl.ai",
            "https://evilbfl.ai/x",
            "https://api.bfl.ai:8443/x",
            "file:///etc/passwd",
            "https://api.bfl.ai/x y",
        ] {
            assert!(!bfl_address(refused, real), "{refused}");
        }
        let stand_in = "http://127.0.0.1:4010";
        assert!(bfl_address("http://127.0.0.1:4010/poll/1", stand_in));
        assert!(!bfl_address("http://127.0.0.1:40100/poll/1", stand_in));
        assert!(!bfl_address("https://api.bfl.ai/poll/1", stand_in));
    }

    #[test]
    fn a_refusal_is_said_in_the_providers_words_with_what_to_do() {
        let blocked = refusal(
            Provider::OpenAi,
            400,
            &json!({ "error": { "type": "image_generation_user_error",
                "code": "moderation_blocked", "message": "Your request was rejected.",
                "moderation_details": { "moderation_stage": "input",
                    "categories": ["harassment"] } } }),
        );
        assert!(blocked.contains("moderation blocked"), "{blocked}");
        assert!(blocked.contains("at the input") && blocked.contains("harassment"));
        assert!(blocked.contains("\"Your request was rejected.\""));
        let key = refusal(
            Provider::OpenAi,
            401,
            &json!({ "error": { "message": "Incorrect API key provided" } }),
        );
        assert!(key.contains("check OPENAI_API_KEY"), "{key}");
        let credit = refusal(
            Provider::Bfl,
            402,
            &json!({ "detail": "Insufficient credits" }),
        );
        assert!(credit.contains("no credit left") && credit.contains("Insufficient credits"));
        let field = refusal(
            Provider::Bfl,
            422,
            &json!({ "detail": [{ "loc": ["body", "width"], "msg": "too small", "type": "x" }] }),
        );
        assert!(field.contains("width: too small"), "{field}");
        let limit = refusal(Provider::Bfl, 429, &Value::Null);
        assert!(limit.contains("wait and ask again"), "{limit}");
    }
}
