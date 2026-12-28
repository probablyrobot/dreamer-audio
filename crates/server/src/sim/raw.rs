//! ngspice's binary raw file: one or more plots, each a text header and
//! then its numbers, eight bytes each, point by point.

/// One column of a plot.
#[derive(Debug, Clone, PartialEq)]
pub struct Vector {
    /// In small letters, as ngspice writes it: `v(out)`, `i(v_9v)`,
    /// `time`, `frequency`.
    pub name: String,
    /// `voltage`, `current`, `time`, `frequency`.
    pub kind: String,
    pub real: Vec<f64>,
    /// The imaginary parts, in a complex plot.
    pub imag: Option<Vec<f64>>,
}

/// The result of one analysis.
#[derive(Debug, Clone, PartialEq)]
pub struct Plot {
    /// `Operating Point`, `AC Analysis`, `Transient Analysis`.
    pub name: String,
    pub vectors: Vec<Vector>,
}

impl Plot {
    /// A vector by name, capitals or not.
    pub fn vector(&self, name: &str) -> Option<&Vector> {
        let name = name.to_ascii_lowercase();
        self.vectors.iter().find(|vector| vector.name == name)
    }

    /// How many points every vector has.
    pub fn points(&self) -> usize {
        self.vectors.first().map_or(0, |vector| vector.real.len())
    }
}

/// A header, and where its numbers start.
struct Header {
    name: String,
    complex: bool,
    variables: Vec<(String, String)>,
    /// As the header says; 0 while ngspice is still writing.
    points: usize,
    data: usize,
}

fn header(bytes: &[u8], from: usize) -> Result<Option<Header>, String> {
    let mut at = from;
    let mut found = Header {
        name: String::new(),
        complex: false,
        variables: Vec::new(),
        points: 0,
        data: 0,
    };
    let mut wanted = 0;
    let mut in_variables = false;
    loop {
        let Some(length) = bytes[at..].iter().position(|byte| *byte == b'\n') else {
            // Nothing but blank space after the last plot.
            return if bytes[from..].iter().all(u8::is_ascii_whitespace) {
                Ok(None)
            } else {
                Err("the raw file ends inside a header".to_owned())
            };
        };
        let line = String::from_utf8_lossy(&bytes[at..at + length]).into_owned();
        at += length + 1;
        if line.starts_with("Binary:") {
            found.data = at;
            break;
        }
        if line.starts_with("Values:") {
            return Err("the raw file is text, not binary".to_owned());
        }
        if in_variables && found.variables.len() < wanted {
            let mut fields = line.split_whitespace();
            let (Some(_), Some(name), Some(kind)) = (fields.next(), fields.next(), fields.next())
            else {
                return Err(format!("a variable of the raw file reads `{line}`"));
            };
            found
                .variables
                .push((name.to_ascii_lowercase(), kind.to_owned()));
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key {
            "Plotname" => value.clone_into(&mut found.name),
            "Flags" => found.complex = value.split_whitespace().any(|flag| flag == "complex"),
            "No. Variables" => {
                wanted = value
                    .parse()
                    .map_err(|_| format!("the raw file has `{value}` variables"))?;
            }
            "No. Points" => {
                found.points = value
                    .parse()
                    .map_err(|_| format!("the raw file has `{value}` points"))?;
            }
            "Variables" => in_variables = true,
            _ => {}
        }
    }
    if found.variables.len() != wanted || wanted == 0 {
        return Err(format!(
            "the raw file names {} of its {wanted} variables",
            found.variables.len()
        ));
    }
    Ok(Some(found))
}

/// Whether a header that says no points is a finished plot's: another
/// plot's header comes straight after it, where a plot being written has
/// its numbers.
fn finished_empty(bytes: &[u8], header: &Header) -> bool {
    header.points == 0
        && [&b"Title:"[..], b"Plotname:"]
            .iter()
            .any(|start| bytes[header.data..].starts_with(start))
}

/// Reads a raw file. A file ngspice was still writing gives the points
/// that are whole.
pub fn parse(bytes: &[u8]) -> Result<Vec<Plot>, String> {
    let mut plots = Vec::new();
    let mut at = 0;
    while let Some(header) = header(bytes, at)? {
        let numbers = if header.complex { 2 } else { 1 };
        let row = header.variables.len() * numbers * 8;
        let there = (bytes.len() - header.data) / row;
        // A header with no points yet is a plot being written: it is the
        // last one, and has as many points as are there. Unless another
        // plot's header comes straight after it: then it is a finished
        // plot of an analysis that gave nothing, and what follows is not
        // its numbers.
        let finished_empty = finished_empty(bytes, &header);
        let points = if finished_empty {
            0
        } else if header.points == 0 {
            there
        } else if header.points > there {
            return Err(format!(
                "the raw file says {} points and holds {there}",
                header.points
            ));
        } else {
            header.points
        };
        let mut vectors: Vec<Vector> = header
            .variables
            .iter()
            .map(|(name, kind)| Vector {
                name: name.clone(),
                kind: kind.clone(),
                real: Vec::with_capacity(points),
                imag: header.complex.then(|| Vec::with_capacity(points)),
            })
            .collect();
        let number = |at: usize| {
            let mut eight = [0; 8];
            eight.copy_from_slice(&bytes[at..at + 8]);
            f64::from_le_bytes(eight)
        };
        for point in 0..points {
            for (column, vector) in vectors.iter_mut().enumerate() {
                let here = header.data + point * row + column * numbers * 8;
                vector.real.push(number(here));
                if let Some(imag) = &mut vector.imag {
                    imag.push(number(here + 8));
                }
            }
        }
        plots.push(Plot {
            name: header.name,
            vectors,
        });
        if finished_empty {
            at = header.data;
            continue;
        }
        if header.points == 0 {
            // Still being written: nothing whole comes after it.
            break;
        }
        at = header.data + points * row;
    }
    Ok(plots)
}

/// How far a plot that is still being written has come: the newest value
/// of its first variable (the time, the frequency). `None` before the
/// first point.
pub fn newest(bytes: &[u8]) -> Option<f64> {
    let mut at = 0;
    let mut last = None;
    while let Ok(Some(header)) = header(bytes, at) {
        if finished_empty(bytes, &header) {
            at = header.data;
            continue;
        }
        let row = header.variables.len() * if header.complex { 16 } else { 8 };
        let there = (bytes.len() - header.data) / row;
        let points = if header.points == 0 {
            there
        } else {
            header.points.min(there)
        };
        if points > 0 {
            let here = header.data + (points - 1) * row;
            let mut eight = [0; 8];
            eight.copy_from_slice(&bytes[here..here + 8]);
            last = Some(f64::from_le_bytes(eight));
        }
        at = header.data + points * row;
        if header.points == 0 {
            break;
        }
    }
    last
}

/// Of the start of a raw file whose first plot is still being written:
/// where its numbers begin, and how many bytes a point takes.
pub fn layout(start: &[u8]) -> Option<(u64, u64)> {
    let header = header(start, 0).ok()??;
    let row = header.variables.len() * if header.complex { 16 } else { 8 };
    (header.points == 0).then_some((header.data as u64, row as u64))
}

/// A raw file as ngspice writes it, for tests that have no ngspice.
pub fn written(plots: &[Plot]) -> Vec<u8> {
    let mut out = Vec::new();
    for plot in plots {
        let complex = plot.vectors.iter().any(|vector| vector.imag.is_some());
        out.extend_from_slice(
            format!(
                "Title: * written\nDate: never\nPlotname: {}\nFlags: {}\nNo. Variables: {}\n\
                 No. Points: {}\nVariables:\n",
                plot.name,
                if complex { "complex" } else { "real" },
                plot.vectors.len(),
                plot.points()
            )
            .as_bytes(),
        );
        for (index, vector) in plot.vectors.iter().enumerate() {
            out.extend_from_slice(
                format!("\t{index}\t{}\t{}\n", vector.name, vector.kind).as_bytes(),
            );
        }
        out.extend_from_slice(b"Binary:\n");
        for point in 0..plot.points() {
            for vector in &plot.vectors {
                out.extend_from_slice(&vector.real[point].to_le_bytes());
                if complex {
                    let imag = vector.imag.as_ref().map_or(0.0, |imag| imag[point]);
                    out.extend_from_slice(&imag.to_le_bytes());
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plots() -> Vec<Plot> {
        let vector = |name: &str, kind: &str, real: &[f64], imag: Option<&[f64]>| Vector {
            name: name.to_owned(),
            kind: kind.to_owned(),
            real: real.to_vec(),
            imag: imag.map(<[f64]>::to_vec),
        };
        vec![
            Plot {
                name: "AC Analysis".to_owned(),
                vectors: vec![
                    vector("frequency", "frequency", &[10.0, 100.0], Some(&[0.0, 0.0])),
                    vector("v(out)", "voltage", &[1.0, 0.5], Some(&[-0.1, -0.5])),
                ],
            },
            Plot {
                name: "Operating Point".to_owned(),
                vectors: vec![
                    vector("v(out)", "voltage", &[4.5], None),
                    vector("i(v_9v)", "current", &[-1.5e-3], None),
                ],
            },
        ]
    }

    #[test]
    fn a_raw_file_reads_back_plot_by_plot() {
        let bytes = written(&plots());
        assert_eq!(parse(&bytes).unwrap(), plots());
        let read = parse(&bytes).unwrap();
        assert_eq!(read[1].vector("V(OUT)").unwrap().real, [4.5]);
        assert_eq!(read[0].points(), 2);
        assert!(read[1].vector("v(in)").is_none());
        // Blank space after the last plot is not another plot.
        let mut padded = bytes.clone();
        padded.extend_from_slice(b"\n\n");
        assert_eq!(parse(&padded).unwrap().len(), 2);
    }

    #[test]
    fn a_finished_plot_of_no_points_is_not_the_one_being_written() {
        let plot = |name: &str, values: &[f64]| Plot {
            name: name.to_owned(),
            vectors: vec![
                Vector {
                    name: "time".to_owned(),
                    kind: "time".to_owned(),
                    real: values.to_vec(),
                    imag: None,
                },
                Vector {
                    name: "v(out)".to_owned(),
                    kind: "voltage".to_owned(),
                    real: values.iter().map(|value| value * 2.0).collect(),
                    imag: None,
                },
            ],
        };
        // An analysis that gave nothing, then two that gave something:
        // the first plot says no points and is whole, and the header
        // after it is not its numbers.
        let bytes = written(&[
            plot("Operating Point", &[]),
            plot("Transient Analysis", &[0.0, 1e-3, 2e-3]),
            plot("Transient Analysis", &[5.0]),
        ]);
        assert!(String::from_utf8_lossy(&bytes).contains("No. Points: 0"));
        let read = parse(&bytes).unwrap();
        let points: Vec<usize> = read.iter().map(Plot::points).collect();
        assert_eq!(points, [0, 3, 1]);
        assert_eq!(read[1].vector("v(out)").unwrap().real, [0.0, 2e-3, 4e-3]);
        assert_eq!(read[2].vector("time").unwrap().real, [5.0]);
        assert_eq!(newest(&bytes), Some(5.0));
        // Alone, or last, it is a plot of no points either way.
        let alone = written(&[plot("Operating Point", &[])]);
        assert_eq!(parse(&alone).unwrap()[0].points(), 0);
    }

    #[test]
    fn a_file_still_being_written_gives_the_points_that_are_whole() {
        let transient = Plot {
            name: "Transient Analysis".to_owned(),
            vectors: vec![
                Vector {
                    name: "time".to_owned(),
                    kind: "time".to_owned(),
                    real: vec![0.0, 1e-3, 2e-3],
                    imag: None,
                },
                Vector {
                    name: "v(out)".to_owned(),
                    kind: "voltage".to_owned(),
                    real: vec![0.0, 0.5, 0.9],
                    imag: None,
                },
            ],
        };
        let whole = written(std::slice::from_ref(&transient));
        // As ngspice leaves it while it runs: no count yet, and the last
        // point half written.
        let text = String::from_utf8_lossy(&whole).replace("No. Points: 3", "No. Points: 0");
        let start = text.find("Binary:\n").unwrap() + 8;
        let mut running = text.as_bytes()[..start].to_vec();
        running.extend_from_slice(&whole[whole.len() - 48..whole.len() - 5]);
        assert_eq!(newest(&running), Some(1e-3));
        let read = parse(&running).unwrap();
        assert_eq!(read[0].vector("time").unwrap().real, [0.0, 1e-3]);
        assert_eq!(newest(&running[..start]), None);
        assert_eq!(newest(&whole), Some(2e-3));
    }

    #[test]
    fn what_is_not_a_raw_file_is_refused_with_a_reason() {
        assert_eq!(parse(b"").unwrap(), []);
        assert_eq!(
            parse(b"Title: x\nPlotname: y\n").unwrap_err(),
            "the raw file ends inside a header"
        );
        assert_eq!(
            parse(b"Title: x\nNo. Variables: 1\nVariables:\n\t0\tv(a)\tvoltage\nValues:\n")
                .unwrap_err(),
            "the raw file is text, not binary"
        );
        let short = b"Plotname: y\nFlags: real\nNo. Variables: 1\nNo. Points: 4\nVariables:\n\t0\tv(a)\tvoltage\nBinary:\n12345678";
        assert_eq!(
            parse(short).unwrap_err(),
            "the raw file says 4 points and holds 1"
        );
    }
}
