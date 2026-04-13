//! Creative brief — everything the designer asks a creator to describe
//! before game generation kicks off. Can be loaded from a TOML file
//! (`--design-file`) or collected interactively (`setup` subcommand).
//!
//! The brief is serialized into a structured block inside the initial
//! user message passed to Claude.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Brief {
    /// One-sentence pitch (equivalent to the old --prompt).
    pub pitch: String,
    pub creative: Creative,
    pub characters: Characters,
    /// World objects — inanimate items the creator wants in-world
    /// (e.g. "vending machines", "telephone booths", "dumpsters",
    /// "flickering neon signs"). Claude is free to turn these into
    /// set dressing, pickups, or interactive triggers.
    #[serde(default)]
    pub objects: Vec<String>,
    pub audio: AudioPlan,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Creative {
    /// Where and when the game takes place.
    pub setting: String,
    /// Mood / aesthetic / tone.
    pub vibe: String,
    /// Things to avoid — style, content, themes (anti-prompt).
    #[serde(default)]
    pub avoid: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Characters {
    pub protagonist: Character,
    pub antagonist: Character,
    pub supporting: Character,
    /// 0–3 additional characters (allies, rivals, NPCs…).
    #[serde(default)]
    pub extras: Vec<Character>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Character {
    pub name: String,
    pub description: String,
    /// Optional role label: "ally", "rival", "narrator", etc.
    #[serde(default)]
    pub role: String,
}

/// Proposed audio loops. Standard set per the creator's request:
/// a main theme, a protagonist theme, per-scene themes, and
/// encounter/ambient stingers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioPlan {
    pub loops: Vec<AudioLoop>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioLoop {
    /// Short snake_case id — becomes the asset key in `assets.audio`.
    pub id: String,
    /// When this loop plays (e.g. "title screen", "on Byte entering
    /// a new level", "during Hacker King fight").
    pub when: String,
    /// Creative description feeding the music generator.
    pub description: String,
}

impl AudioPlan {
    /// Reasonable defaults the setup wizard proposes; creator can accept
    /// or edit.
    pub fn default_proposal() -> Self {
        Self {
            loops: vec![
                AudioLoop {
                    id: "theme".into(),
                    when: "title screen, menus".into(),
                    description:
                        "Main game theme — memorable 8-bit melody capturing the overall vibe".into(),
                },
                AudioLoop {
                    id: "protagonist_theme".into(),
                    when: "when the protagonist is introduced or enters a new level".into(),
                    description: "Upbeat 8-bit leitmotif for the hero — quick tempo, bright lead"
                        .into(),
                },
                AudioLoop {
                    id: "antagonist_theme".into(),
                    when: "when the antagonist appears or during boss fight".into(),
                    description: "Menacing minor-key chiptune with heavy bass and dissonant leads"
                        .into(),
                },
                AudioLoop {
                    id: "scene_level_1".into(),
                    when: "during exploration of the primary setting".into(),
                    description:
                        "Ambient driving loop for the main level — medium tempo, atmospheric".into(),
                },
                AudioLoop {
                    id: "victory_sting".into(),
                    when: "on level complete / quest completion".into(),
                    description: "Triumphant 2–3 second jingle, major key, rising arpeggio".into(),
                },
                AudioLoop {
                    id: "game_over".into(),
                    when: "on player death".into(),
                    description: "Short descending 2-second 8-bit game-over jingle".into(),
                },
            ],
        }
    }
}

impl Brief {
    pub fn load(path: &Path) -> Result<Self> {
        let txt =
            std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
        toml::from_str(&txt).with_context(|| format!("parse {}", path.display()))
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let txt = toml::to_string_pretty(self)?;
        std::fs::write(path, txt)?;
        Ok(())
    }

    /// Render the brief as a human-readable block to inject into the
    /// initial user message. Structured so Claude can parse it easily.
    pub fn render(&self) -> String {
        let mut s = String::new();
        use std::fmt::Write;
        let _ = writeln!(s, "# Pitch\n{}\n", self.pitch);
        let _ = writeln!(s, "# Creative direction");
        let _ = writeln!(s, "- Setting: {}", self.creative.setting);
        let _ = writeln!(s, "- Vibe: {}", self.creative.vibe);
        if !self.creative.avoid.trim().is_empty() {
            let _ = writeln!(s, "- AVOID (anti-prompt): {}", self.creative.avoid);
        }
        let _ = writeln!(s, "\n# Characters");
        let fmt_char = |c: &Character, label: &str, s: &mut String| {
            let role = if c.role.is_empty() {
                String::new()
            } else {
                format!(" ({})", c.role)
            };
            let _ = writeln!(s, "- **{label}{role}** — {}: {}", c.name, c.description);
        };
        fmt_char(&self.characters.protagonist, "Protagonist", &mut s);
        fmt_char(&self.characters.antagonist, "Antagonist", &mut s);
        fmt_char(&self.characters.supporting, "Supporting", &mut s);
        for (i, c) in self.characters.extras.iter().enumerate() {
            fmt_char(c, &format!("Extra {}", i + 1), &mut s);
        }
        if !self.objects.is_empty() {
            let _ = writeln!(s, "\n# World objects to include");
            for o in &self.objects {
                let _ = writeln!(s, "- {o}");
            }
        }
        let _ = writeln!(s, "\n# Audio loops to produce");
        let _ = writeln!(
            s,
            "Generate each of the following as a distinct music/loop asset, using the given id as `save_as` (and as the key in `assets.audio`):"
        );
        for a in &self.audio.loops {
            let _ = writeln!(
                s,
                "- `{}` — plays {}. Style: {}",
                a.id, a.when, a.description
            );
        }
        let _ = writeln!(
            s,
            "\nAt minimum the `scene_level_1` loop MUST be assigned to `world.music` for the first level."
        );
        s
    }
}

// --------------------------------------------------------------------------
// Interactive setup
// --------------------------------------------------------------------------

use dialoguer::{Confirm, Input, theme::ColorfulTheme};

fn ask(prompt: &str, default: Option<&str>) -> Result<String> {
    let theme = ColorfulTheme::default();
    let mut b: Input<String> = Input::with_theme(&theme).with_prompt(prompt);
    if let Some(d) = default {
        b = b.default(d.to_string());
    }
    b.allow_empty(true).interact_text().map_err(Into::into)
}

fn ask_char(label: &str, default_name: &str, default_desc: &str) -> Result<Character> {
    println!("\n-- {label} --");
    let name = ask(&format!("{label} name"), Some(default_name))?;
    let description = ask(&format!("{label} description"), Some(default_desc))?;
    let role = ask(&format!("{label} role (optional)"), Some(""))?;
    Ok(Character {
        name,
        description,
        role,
    })
}

pub fn interactive() -> Result<Brief> {
    let theme = ColorfulTheme::default();
    println!("\n╭─── game-designer setup ───╮\n");

    let pitch = ask(
        "One-sentence pitch",
        Some("Educational side-scroller teaching network security"),
    )?;

    println!("\n# Creative direction");
    let setting = ask(
        "Setting (where/when)",
        Some("1950s NYC rooftops at dusk, film-noir chiaroscuro"),
    )?;
    let vibe = ask(
        "Vibe / mood",
        Some("cute 8-bit pulp adventure with wry humor"),
    )?;
    let avoid = ask(
        "Avoid (anti-prompt — style/content to exclude)",
        Some("gore, mature themes, photorealism"),
    )?;

    println!("\n# Characters");
    let protagonist = ask_char(
        "Protagonist",
        "Byte",
        "A plucky white terrier with angular 8-bit geometry, wearing a tiny fedora and trench coat",
    )?;
    let antagonist = ask_char(
        "Antagonist",
        "The Hacker King",
        "Shadowy figure in a leather jacket festooned with glowing USB ports, barking orders at malware minions",
    )?;
    let supporting = ask_char(
        "Supporting",
        "Chip",
        "A wise cracking carrier pigeon who delivers quest tips from a rooftop antenna",
    )?;

    let extras_count: u32 = Input::with_theme(&theme)
        .with_prompt("How many extra characters? (0-3)")
        .default(0)
        .interact_text()?;
    let extras_count = extras_count.min(3);
    let mut extras = Vec::new();
    for i in 0..extras_count {
        extras.push(ask_char(&format!("Extra #{}", i + 1), "", "")?);
    }

    println!("\n# Inanimate objects — set dressing and interactables");
    let objects_raw = ask(
        "World objects (comma-separated)",
        Some("water towers, neon signs, fire escapes, telephone booths, steaming vents"),
    )?;
    let objects: Vec<String> = objects_raw
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    println!("\n# Audio loops");
    let proposal = AudioPlan::default_proposal();
    println!("Proposed standard loops:");
    for a in &proposal.loops {
        println!("  - {:22} — plays {}", a.id, a.when);
    }
    let accept = Confirm::with_theme(&theme)
        .with_prompt("Accept these defaults? (choose no to edit each)")
        .default(true)
        .interact()?;
    let audio = if accept {
        proposal
    } else {
        edit_audio(proposal)?
    };

    Ok(Brief {
        pitch,
        creative: Creative {
            setting,
            vibe,
            avoid,
        },
        characters: Characters {
            protagonist,
            antagonist,
            supporting,
            extras,
        },
        objects,
        audio,
    })
}

fn edit_audio(mut plan: AudioPlan) -> Result<AudioPlan> {
    let theme = ColorfulTheme::default();
    for a in &mut plan.loops {
        let keep = Confirm::with_theme(&theme)
            .with_prompt(format!("Keep loop '{}'?", a.id))
            .default(true)
            .interact()?;
        if !keep {
            a.id = String::new();
            continue;
        }
        a.when = ask(&format!("  when '{}' plays", a.id), Some(&a.when))?;
        a.description = ask(&format!("  '{}' description", a.id), Some(&a.description))?;
    }
    plan.loops.retain(|a| !a.id.is_empty());
    Ok(plan)
}
