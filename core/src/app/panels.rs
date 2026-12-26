//! What there is to press in the panels that Computer Dive itself has on the screen, widgets and the one for the user's own voice. They can't be read as
//! apps are, and a click by place goes through them to what lies beneath, so their pages say what they have and it is pressed by name.
use super::*;

#[derive(Clone, Default, serde::Deserialize)]
#[serde(default)]
struct Control {
    id: String,
    widget: String,
    panel: String,
    role: String,
    name: String,
    state: String,
    rect: [f64; 4],
}

struct Pressing {
    at: Instant,
    widget: String,
    /// None once the press has been told.
    back: Option<Vec<String>>,
}

#[derive(Default)]
pub struct Panels {
    now: Mutex<Vec<Control>>,
    /// Each keeps its number for as long as we run.
    numbers: Mutex<Vec<String>>,
    /// Until when our windows let a click through.
    pub passing: Mutex<Option<Instant>>,
    /// The widget something was pressed in just now, and what it has said to that.
    pressed: Mutex<Option<Pressing>>,
    said: Notify,
}

impl App {
    /// The pages say what there is to press.
    pub fn panel_controls(&self, all: &Value) {
        *self.panels.now.lock().unwrap() = serde_json::from_value(all.clone()).unwrap_or_default();
    }

    fn numbered(&self) -> Vec<(usize, Control)> {
        let mut numbers = self.panels.numbers.lock().unwrap();
        let now = self.panels.now.lock().unwrap().clone();
        now.into_iter().map(|c| {
            let n = numbers.iter().position(|i| *i == c.id).unwrap_or_else(|| {
                numbers.push(c.id.clone());
                numbers.len() - 1
            });
            (n + 1, c)
        }).collect()
    }

    /// A line for each, as the controls of an app are told.
    pub(super) fn panel_lines(&self) -> Vec<String> {
        self.numbered().into_iter().map(|(n, c)| {
            let state = if c.state.is_empty() { String::new() } else { format!("{}, ", c.state) };
            format!("p{n} {} \"{}\" ({state}in your own panel \"{}\")", c.role, c.name, c.panel)
        }).collect()
    }

    /// The one of ours that `on` names, by its number or its name.
    pub(super) fn own_control(&self, on: &str) -> Option<usize> {
        let all = self.numbered();
        match on.strip_prefix('p').and_then(|n| n.parse::<usize>().ok()) {
            Some(n) => all.iter().any(|c| c.0 == n).then_some(n),
            None => {
                let on = matching::norm(on);
                all.iter().find(|c| !on.is_empty() && matching::norm(&c.1.name) == on).map(|c| c.0)
            }
        }
    }

    pub(super) async fn press_own(&self, n: usize, button: &str, count: u32, set: Option<bool>) -> Result<String> {
        let c = self.numbered().into_iter().find(|c| c.0 == n).map(|c| c.1).ok_or_else(|| anyhow!("p{n} is gone"))?;
        let what = format!("\"{}\" in your own panel \"{}\"", c.name, c.panel);
        if c.state == "disabled" {
            bail!("{what} can't be pressed now");
        }
        if set.is_some_and(|s| s == (c.state == "checked")) {
            return Ok(format!("{what} was already {}", if c.state == "checked" { "ticked" } else { "unticked" }));
        }
        if let Some(q) = gate::press(&c.name) {
            self.weigh(q, "in your own panel").await?;
        }
        let d = self.desk.as_ref().ok_or_else(|| anyhow!("no desktop control here"))?;
        let place = |c: &Control| (c.rect[0] + c.rect[2] / 2.0, c.rect[1] + c.rect[3] / 2.0);
        let _h = self.hands.lock().await;
        let (x, y) = place(&c);
        self.cursor(x, y, "click");
        // A click by place a moment ago had our windows let it through, and they may still.
        let passing = *self.panels.passing.lock().unwrap();
        if let Some(t) = passing {
            tokio::time::sleep_until(t.into()).await;
        }
        // The panel may have moved, changed or gone while all that was waited for.
        let c = self.numbered().into_iter().find(|p| p.0 == n && p.1.name == c.name && p.1.state != "disabled").map(|p| p.1).ok_or_else(|| anyhow!("{what} is gone or can't be pressed any longer"))?;
        let (x, y) = place(&c);
        let said = self.panels.said.notified();
        tokio::pin!(said);
        said.as_mut().enable();
        *self.panels.pressed.lock().unwrap() = Some(Pressing { at: Instant::now(), widget: c.widget.clone(), back: Some(vec![]) });
        d.click(x, y, button, count).await?;
        if !c.widget.is_empty() {
            let _ = tokio::time::timeout(Duration::from_millis(600), said).await;
        }
        let back = self.panels.pressed.lock().unwrap().as_mut().and_then(|p| p.back.take()).unwrap_or_default();
        let back = if back.is_empty() { String::new() } else { format!("; it sent <page>{}</page>", crate::prompt::outside(&clip(&back.join(", "), 600))) };
        Ok(format!("pressed {what}{back}"))
    }

    /// Whether what a widget sent came of our own press, and so is no word of the user's; true: too late to go with what came of the press.
    pub fn own_press(&self, widget: &str, data: &str) -> Option<bool> {
        let mut p = self.panels.pressed.lock().unwrap();
        let p = p.as_mut().filter(|p| p.widget == widget && p.at.elapsed() < Duration::from_millis(1500))?;
        let late = p.back.as_mut().map(|all| all.push(data.into())).is_none();
        self.panels.said.notify_waiters();
        Some(late)
    }
}
