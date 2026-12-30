//! The few things Fjær remembers, kept in a small text file you can open in Notepad.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Where the main window was: left, top, width, height.
    pub window: Option<[i32; 4]>,
    pub maximized: bool,
    /// Top-left corner of the mini player.
    pub mini_at: Option<[i32; 2]>,
    /// Show the mini player whenever the main window is out of the way.
    pub mini: bool,
    /// Closing the window while a song plays keeps it playing.
    pub keep_playing: bool,
    /// The "still playing" hint has been shown.
    pub hinted: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { window: None, maximized: false, mini_at: None, mini: true, keep_playing: true, hinted: false }
    }
}

impl Settings {
    /// Reads what it can. Unknown or damaged lines are skipped, never an error.
    pub fn parse(text: &str) -> Self {
        let mut settings = Settings::default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            let value = value.trim();
            match key.trim() {
                "window" => settings.window = numbers(value).filter(|[_, _, w, h]| *w > 0 && *h > 0),
                "maximized" => set(&mut settings.maximized, value),
                "mini_at" => settings.mini_at = numbers(value),
                "mini" => set(&mut settings.mini, value),
                "keep_playing" => set(&mut settings.keep_playing, value),
                "hinted" => set(&mut settings.hinted, value),
                _ => {}
            }
        }
        settings
    }

    pub fn text(&self) -> String {
        let word = |on: bool| if on { "yes" } else { "no" };
        let list = |numbers: &[i32]| numbers.iter().map(i32::to_string).collect::<Vec<_>>().join(", ");
        let mut lines = vec!["# Fjær settings. Delete this file to start fresh.".to_owned()];
        if let Some(window) = self.window {
            lines.push(format!("window = {}", list(&window)));
        }
        if let Some(mini_at) = self.mini_at {
            lines.push(format!("mini_at = {}", list(&mini_at)));
        }
        for (key, on) in [
            ("maximized", self.maximized),
            ("mini", self.mini),
            ("keep_playing", self.keep_playing),
            ("hinted", self.hinted),
        ] {
            lines.push(format!("{key} = {}", word(on)));
        }
        lines.join("\r\n") + "\r\n"
    }
}

fn set(target: &mut bool, value: &str) {
    match value {
        "yes" => *target = true,
        "no" => *target = false,
        _ => {}
    }
}

fn numbers<const N: usize>(value: &str) -> Option<[i32; N]> {
    let list: Vec<i32> = value.split(',').map(|n| n.trim().parse().ok()).collect::<Option<_>>()?;
    list.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_round_trip() {
        let settings = Settings {
            window: Some([-1200, 40, 1100, 760]),
            maximized: true,
            mini_at: Some([1500, -20]),
            mini: false,
            keep_playing: false,
            hinted: true,
        };
        assert_eq!(Settings::parse(&settings.text()), settings);
        assert_eq!(Settings::parse(&Settings::default().text()), Settings::default());
    }

    #[test]
    fn shrugs_off_damage() {
        let damaged =
            "window = 1, 2, three, 4\nmini_at = 5\nmini = perhaps\n===\nkeep_playing = no\nwhat = ever\n\u{0}";
        assert_eq!(Settings::parse(damaged), Settings { keep_playing: false, ..Settings::default() });
        assert_eq!(Settings::parse("window = 0, 0, 0, -5"), Settings::default());
        assert_eq!(Settings::parse("window = 99999999999, 0, 1, 1"), Settings::default());
        assert_eq!(Settings::parse(""), Settings::default());
    }
}
