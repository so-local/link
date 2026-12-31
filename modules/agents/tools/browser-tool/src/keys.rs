//! A key press by its name, as DevTools takes it.

use anyhow::{Context, Result, bail};

/// A key `key` presses, with the modifiers held for it, as DevTools'
/// `Input.dispatchKeyEvent` takes them.
#[derive(Debug, PartialEq)]
pub(crate) struct Press {
    pub modifiers: Vec<Held>,
    /// The key as DevTools names it: the character it types, or its name.
    pub key: String,
    pub code: String,
    pub virtual_key: u32,
    /// What it types: none while Control, Alt or Meta is held.
    pub text: String,
}

impl Press {
    /// Whether it pastes: `v` with Control, or with macOS's Meta.
    pub(crate) fn pastes(&self) -> bool {
        self.commands("v")
    }

    /// Whether it copies: `c` or `x` with Control, or with macOS's Meta.
    pub(crate) fn copies(&self) -> bool {
        self.commands("c") || self.commands("x")
    }

    fn commands(&self, key: &str) -> bool {
        self.key.eq_ignore_ascii_case(key)
            && self
                .modifiers
                .iter()
                .any(|held| held.name == "Control" || held.name == "Meta")
    }
}

/// A modifier held for a [`Press`].
#[derive(Debug, PartialEq)]
pub(crate) struct Held {
    pub name: String,
    pub code: String,
    pub virtual_key: u32,
    pub bit: u32,
}

/// `combo` as Playwright's `press` reads it: a key (`Enter`) or one
/// character (`a`), after any modifiers each joined by `+` (`Control+a`,
/// `Shift++`). A name it doesn't know is refused, saying what it takes.
pub(crate) fn pressed(combo: &str) -> Result<Press> {
    let settings = crate::settings::get();
    // `+` itself is a key: the last of `Shift++`, or the whole of `+`.
    let (modifiers, last) = match combo {
        "+" => ("", "+"),
        _ if combo.ends_with("++") => (&combo[..combo.len() - 2], "+"),
        _ => combo.rsplit_once('+').unwrap_or(("", combo)),
    };
    let mut held: Vec<Held> = Vec::new();
    for name in modifiers.split('+').filter(|_| !modifiers.is_empty()) {
        let modifier = settings.modifiers.get(name).with_context(|| {
            format!(
                "{name:?} in {combo:?} isn't a modifier: {}, each before + and the key",
                settings
                    .modifiers
                    .keys()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })?;
        if held.iter().all(|h| h.name != name) {
            held.push(Held {
                name: name.to_string(),
                code: modifier.code.clone(),
                virtual_key: modifier.virtual_key,
                bit: modifier.bit,
            });
        }
    }
    let shifted = held.iter().any(|h| h.name == "Shift");
    let typing = held.iter().all(|h| h.name == "Shift");
    let mut chars = last.chars();
    let press = match (chars.next(), chars.next(), settings.keys.get(last)) {
        (_, _, Some(key)) => Press {
            modifiers: held,
            // DevTools names the space bar's key by the character it types.
            key: if key.text == " " {
                " ".into()
            } else {
                last.into()
            },
            code: key.code.clone(),
            virtual_key: key.virtual_key,
            text: if typing {
                key.text.clone()
            } else {
                String::new()
            },
        },
        (Some(c), None, None) if !c.is_control() => {
            let c = match shifted {
                true => c.to_ascii_uppercase(),
                false => c,
            };
            let upper = c.to_ascii_uppercase();
            let (code, virtual_key) = match upper {
                'A'..='Z' => (format!("Key{upper}"), u32::from(upper)),
                '0'..='9' => (format!("Digit{upper}"), u32::from(upper)),
                _ => (String::new(), 0),
            };
            Press {
                modifiers: held,
                key: c.to_string(),
                code,
                virtual_key,
                text: if typing { c.to_string() } else { String::new() },
            }
        }
        _ => bail!(
            "{last:?} isn't a key: one character, or {}",
            settings.keys.keys().cloned().collect::<Vec<_>>().join(", ")
        ),
    };
    Ok(press)
}
