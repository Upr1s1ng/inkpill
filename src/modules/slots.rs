//! What the closed island shows while nothing is going on: one choice for the left, the centre and
//! the right. Drawn by `ui::shell::collapsed`.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Nothing,
    Clock,
    Date,
    Eyes,
    Battery,
    Devices,
    Weather,
    Event,
    Task,
    Cpu,
    Ram,
    Net,
    Water,
    Focus,
    AiLimit,
}

pub type Slots = [Slot; 3];
pub const DEFAULT: Slots = [Slot::Clock, Slot::Eyes, Slot::Battery];
pub const PLACES: [&str; 3] = ["Left", "Centre", "Right"];

impl Slot {
    /// (slot, name in config.json, label in Settings)
    pub const ALL: [(Slot, &'static str, &'static str); 15] = [
        (Slot::Clock, "clock", "Clock"),
        (Slot::Date, "date", "Date"),
        (Slot::Battery, "battery", "Battery"),
        (Slot::Devices, "devices", "Device battery"),
        (Slot::Weather, "weather", "Weather"),
        (Slot::Event, "event", "Next event"),
        (Slot::Task, "task", "Next task"),
        (Slot::Water, "water", "Water"),
        (Slot::Focus, "focus", "Focus"),
        (Slot::Cpu, "cpu", "Processor"),
        (Slot::Ram, "ram", "Memory"),
        (Slot::Net, "net", "Network"),
        (Slot::AiLimit, "ailimit", "AI limit"),
        (Slot::Eyes, "eyes", "Eyes"),
        (Slot::Nothing, "nothing", "Nothing"),
    ];

    /// Shows what `sysstats` measures, which then has to run.
    pub fn is_stat(self) -> bool {
        matches!(self, Self::Cpu | Self::Ram | Self::Net)
    }
}

pub fn to_text(s: &Slots) -> String {
    s.map(|s| {
        Slot::ALL
            .iter()
            .find(|a| a.0 == s)
            .map_or("nothing", |a| a.1)
    })
    .join(",")
}

/// `None` unless it is three known names.
pub fn from_text(s: &str) -> Option<Slots> {
    let v: Option<Vec<Slot>> = s
        .split(',')
        .map(|n| Slot::ALL.iter().find(|a| a.1 == n.trim()).map(|a| a.0))
        .collect();
    v?.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_are_saved_and_read_back() {
        for (s, ..) in Slot::ALL {
            let v = [s, Slot::Nothing, s];
            assert_eq!(from_text(&to_text(&v)), Some(v));
        }
        assert_eq!(from_text("clock,eyes,battery"), Some(DEFAULT));
        for bad in [
            "",
            "clock",
            "clock,eyes",
            "clock,eyes,battery,net",
            "clock,eyes,stocks",
        ] {
            assert_eq!(from_text(bad), None, "{bad}");
        }
    }
}
