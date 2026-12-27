// The one way a control is made usable or not.
//
// A panel has one function that draws it from its state, and that
// function says of each control why it cannot be used now, or nothing.
// No handler enables or disables anything: it changes the state and
// the panel is drawn again, so a request that fails, is cancelled or
// never answers cannot leave a control off. A control that is off says
// why in its title; `title` is what it says when it is on.
export function able(control, why, title = "") {
  const off = typeof why === "string" && why !== "";
  if (control.disabled !== off) control.disabled = off;
  const said = off ? why : title;
  if (control.title !== said) control.title = said;
  if (off) control.dataset.off = "said";
  else delete control.dataset.off;
}
