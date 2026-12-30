//! Questions from scripts: `inkpill.exe --ask "Deploy?" --buttons Yes,No` shows a card with these
//! buttons, waits, and prints the one that was pressed. It uses a second pipe like the one of the
//! agents (`agent_pipe`), open to programs of the same Windows user only.
//!
//! Exit code: 0 answered, 1 nobody answered or Inkpill isn't running, 2 wrong arguments.

use std::io::Write;

use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};

use super::agent_hook::{call, give_up, give_up_in, watch_the_clock, Lines};
use super::agent_pipe::{account, Door};
use super::agents::plain;
use crate::json_mini::{escape_str, parse, JsonVal};

pub const MAX_BUTTONS: usize = 4;
const MAX_TEXT: usize = 240;
const MAX_LABEL: usize = 24;
/// Seconds a script waits unless it says otherwise, and the longest it may.
const WAIT: u32 = 300;
const MAX_WAIT: u32 = 24 * 3600;

const USAGE: &str = "inkpill.exe --ask \"Deploy?\" [--buttons Yes,No] [--wait SECONDS]\n\
Up to 4 buttons of 24 letters. Prints the button that was pressed.\n";

#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    pub text: String,
    pub buttons: Vec<String>,
    pub secs: u32,
}

impl Question {
    fn ok(self) -> Option<Self> {
        let fits = |s: &str, max| !s.trim().is_empty() && s.chars().count() <= max;
        (fits(&self.text, MAX_TEXT)
            && (1..=MAX_BUTTONS).contains(&self.buttons.len())
            && self.buttons.iter().all(|b| fits(b, MAX_LABEL))
            && (1..=MAX_WAIT).contains(&self.secs))
        .then_some(self)
    }

    /// `args` are those behind the program's name.
    fn from_args(args: &[String]) -> Option<Self> {
        let mut q = Self {
            text: String::new(),
            buttons: vec!["Yes".into(), "No".into()],
            secs: WAIT,
        };
        let mut it = args.iter();
        while let Some(a) = it.next() {
            let v = it.next()?;
            match a.as_str() {
                "--ask" => q.text = v.trim().into(),
                "--buttons" => q.buttons = v.split(',').map(|b| b.trim().to_string()).collect(),
                "--wait" => q.secs = v.parse().ok()?,
                _ => return None,
            }
        }
        q.ok()
    }

    fn to_line(&self) -> String {
        let buttons: Vec<String> = self.buttons.iter().map(|b| escape_str(b)).collect();
        format!(
            "{{\"ask\":{},\"buttons\":[{}],\"secs\":{}}}\n",
            escape_str(&self.text),
            buttons.join(","),
            self.secs
        )
    }

    pub fn from_line(line: &str) -> Option<Self> {
        let v = parse(line.trim()).ok()?;
        let o = v.as_obj()?;
        let Some(JsonVal::Arr(buttons)) = o.get("buttons") else {
            return None;
        };
        Self {
            // Shown as it is, so nothing in it may be invisible.
            text: plain(o.get("ask")?.as_str()?),
            buttons: buttons
                .iter()
                .map(|b| b.as_str().map(plain))
                .collect::<Option<_>>()?,
            secs: o.get("secs")?.as_f64()? as u32,
        }
        .ok()
    }
}

/// Runs `--ask`. Never returns.
pub fn run(args: &[String]) -> ! {
    // Started from a prompt without `$answer = …`, there is no output to write to.
    let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    let Some(q) = Question::from_args(args) else {
        eprint!("{USAGE}");
        give_up(2)
    };
    give_up_in(4000);
    watch_the_clock(1);
    match ask(&q) {
        Ok(Some(answer)) => {
            println!("{answer}");
            give_up(0)
        }
        Ok(None) => eprintln!("No answer"),
        Err(()) => eprintln!("Inkpill isn't running"),
    }
    give_up(1)
}

fn ask(q: &Question) -> Result<Option<&String>, ()> {
    let mut pipe = account(None)
        .and_then(|a| call(&a, Door::Scripts))
        .ok_or(())?;
    pipe.write_all(q.to_line().as_bytes()).map_err(|_| ())?;
    let mut lines = Lines::new(pipe.try_clone().map_err(|_| ())?);
    let hold: u64 = lines
        .next()
        .and_then(|l| l.strip_prefix("hold ")?.parse().ok())
        .ok_or(())?;
    give_up_in(hold + 2000);
    let _ = pipe.write_all(b"y");
    let picked = lines
        .next()
        .and_then(|l| l.strip_prefix("pick ")?.parse::<usize>().ok());
    Ok(picked.and_then(|i| q.buttons.get(i)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &[&str]) -> Vec<String> {
        s.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn arguments() {
        let q = Question::from_args(&args(&[
            "--ask",
            "Deploy?",
            "--buttons",
            "Yes, Not now ,No",
            "--wait",
            "60",
        ]))
        .unwrap();
        assert_eq!(
            (q.text.as_str(), q.buttons.join("|").as_str(), q.secs),
            ("Deploy?", "Yes|Not now|No", 60)
        );
        let q = Question::from_args(&args(&["--ask", "Sure?"])).unwrap();
        assert_eq!((q.buttons.len(), q.secs), (2, WAIT));
        for bad in [
            &["--ask"][..],
            &["--ask", " "],
            &["--ask", "x", "--buttons", ""],
            &["--ask", "x", "--buttons", "a,,b"],
            &["--ask", "x", "--buttons", "a,b,c,d,e"],
            &["--ask", "x", "--wait", "0"],
            &["--ask", "x", "--wait", "soon"],
            &["--ask", "x", "--colour", "red"],
        ] {
            assert!(Question::from_args(&args(bad)).is_none(), "{bad:?}");
        }
        assert!(Question::from_args(&args(&["--ask", &"x".repeat(MAX_TEXT + 1)])).is_none());
    }

    #[test]
    fn a_question_survives_the_pipe() {
        let q = Question {
            text: "Say \"hi\" \\ to Zoë?".into(),
            buttons: vec!["Ja".into(), "Nein".into()],
            secs: 9,
        };
        assert_eq!(Question::from_line(&q.to_line()), Some(q));
        for bad in [
            "",
            "{}",
            "notify x",
            r#"{"ask":"x","buttons":[],"secs":5}"#,
            r#"{"ask":"x","buttons":[1],"secs":5}"#,
            r#"{"ask":"x","buttons":["a"],"secs":-5}"#,
        ] {
            assert_eq!(Question::from_line(bad), None, "{bad}");
        }
    }

    #[test]
    fn hidden_characters_are_shown() {
        let q = Question::from_line(
            "{\"ask\":\"Delete\u{202e} it?\",\"buttons\":[\"Yes\"],\"secs\":5}",
        )
        .unwrap();
        assert!(
            !q.text.contains('\u{202e}') && q.text.contains("202E"),
            "{}",
            q.text
        );
    }
}
