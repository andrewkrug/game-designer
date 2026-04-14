//! Interactive review UI shown between design iterations. Prints a
//! compact summary of the current manifest and asks the creator to
//! accept it, give feedback, or inspect a specific area in detail.

use anyhow::Result;
use dialoguer::{Select, theme::ColorfulTheme};
use game_manifest::{Activity, ActivityKind, Behavior, Entity, GameManifest, Level, SeeTarget};

#[derive(Debug)]
pub enum Decision {
    Accept,
    Revise(String),
}

pub fn review(m: &GameManifest) -> Result<Decision> {
    loop {
        print_summary(m);
        let theme = ColorfulTheme::default();
        let choice = Select::with_theme(&theme)
            .with_prompt("What next?")
            .items(&[
                "Accept — build dist/ and finish",
                "Revise characters / sprites",
                "Revise level maps",
                "Revise activities (learn/see/do/ask)",
                "Revise audio / music",
                "Custom feedback (free-form)",
                "Show full manifest JSON",
                "Show a level map in detail",
            ])
            .default(0)
            .interact()?;

        match choice {
            0 => return Ok(Decision::Accept),
            1 => return Ok(Decision::Revise(prompt_area("characters/sprites")?)),
            2 => return Ok(Decision::Revise(prompt_area("level maps/tile layouts")?)),
            3 => return Ok(Decision::Revise(prompt_area("activities")?)),
            4 => return Ok(Decision::Revise(prompt_area("audio/music")?)),
            5 => {
                let fb = prompt_area("the game")?;
                if !fb.trim().is_empty() {
                    return Ok(Decision::Revise(fb));
                }
            }
            6 => print_full_json(m)?,
            7 => print_level_detail(m)?,
            _ => {}
        }
    }
}

fn prompt_area(area: &str) -> Result<String> {
    use dialoguer::Editor;
    println!(
        "\nOpening editor for feedback on {area}. Describe what to change — be specific about ids, tile coords, or asset keys. Save+quit to submit, leave empty to cancel.\n"
    );
    match Editor::new().edit(&format!("# Feedback on {area}\n\n"))? {
        Some(text) => Ok(text),
        None => Ok(String::new()),
    }
}

fn print_summary(m: &GameManifest) {
    println!("\n━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    println!("  GAME: {}", m.title);
    println!("  {}", m.description);
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");

    println!("\n[player]");
    print_entity("  ", &m.player);

    if !m.enemies.is_empty() {
        println!("\n[enemies]  ({} total)", m.enemies.len());
        for e in &m.enemies {
            print_entity("  ", e);
        }
    }
    if !m.collectibles.is_empty() {
        println!("\n[collectibles/pickups]  ({} total)", m.collectibles.len());
        for e in &m.collectibles {
            print_entity("  ", e);
        }
    }

    println!("\n[activities]  ({} total)", m.activities.len());
    for a in &m.activities {
        print_activity("  ", a);
    }

    println!("\n[levels]  ({} total)", m.mission.levels.len());
    for l in &m.mission.levels {
        let enemy_spawns = l.spawns.len();
        println!(
            "  {}  {}x{} tiles · {} spawns · start=({},{}) · exit=({},{})",
            l.id,
            l.width,
            l.height,
            enemy_spawns,
            l.player_start[0],
            l.player_start[1],
            l.exit[0],
            l.exit[1]
        );
    }

    println!("\n[audio]  ({} tracks)", m.assets.audio.len());
    for (k, v) in &m.assets.audio {
        println!("  {k:20}  →  {v}");
    }
    println!(
        "\n[sprites: {}]  [world.music: {}]",
        m.assets.sprites.len(),
        m.world.music
    );
}

fn print_entity(indent: &str, e: &Entity) {
    let beh = match &e.behavior {
        Behavior::Player { .. } => "player",
        Behavior::Patrol { .. } => "patrol",
        Behavior::Chase { .. } => "chase",
        Behavior::Hazard => "hazard",
        Behavior::Pickup { .. } => "pickup",
        Behavior::ActivityTrigger { activity } => &format!("trigger→{activity}"),
    };
    println!(
        "{indent}{:16} sprite={:22} {:.0}x{:.0}  [{beh}]",
        e.id, e.sprite, e.width, e.height
    );
}

fn print_activity(indent: &str, a: &Activity) {
    let kind = match &a.kind {
        ActivityKind::Learn { body } => format!("learn ({} chars)", body.len()),
        ActivityKind::See(SeeTarget::Url { url, .. }) => format!("see[url] {url}"),
        ActivityKind::See(SeeTarget::Image { image, .. }) => format!("see[image] {image}"),
        ActivityKind::Do {
            target_level,
            target,
            ..
        } => {
            format!(
                "do → level={target_level} tile=({},{})",
                target[0], target[1]
            )
        }
        ActivityKind::Ask {
            options, correct, ..
        } => {
            format!("ask ({} options, correct=#{})", options.len(), correct + 1)
        }
        ActivityKind::Story { pages, speaker, .. } => {
            format!("story ({} pages, speaker={speaker})", pages.len())
        }
    };
    println!("{indent}{:18} [{}]  {}", a.id, kind, a.title);
}

fn print_full_json(m: &GameManifest) -> Result<()> {
    let j = serde_json::to_string_pretty(m)?;
    println!("\n{j}\n");
    Ok(())
}

fn print_level_detail(m: &GameManifest) -> Result<()> {
    let theme = ColorfulTheme::default();
    if m.mission.levels.is_empty() {
        println!("(no levels)");
        return Ok(());
    }
    let labels: Vec<String> = m.mission.levels.iter().map(|l| l.id.clone()).collect();
    let idx = Select::with_theme(&theme)
        .with_prompt("Which level?")
        .items(&labels)
        .default(0)
        .interact()?;
    let l = &m.mission.levels[idx];
    print_level_map(l);
    Ok(())
}

fn print_level_map(l: &Level) {
    use std::collections::HashMap;
    let mut spawn_at: HashMap<(u32, u32), &str> = HashMap::new();
    for s in &l.spawns {
        spawn_at.insert((s.x, s.y), s.entity.as_str());
    }
    println!("\n== level: {} ==  [{}x{}]", l.id, l.width, l.height);
    println!("Legend: '.' empty  '#' solid  '=' platform  '^' hazard");
    println!("        'P' player-start  'X' exit  'o' spawn\n");
    let (ps, ex) = (l.player_start, l.exit);
    for (y, row) in l.tiles.iter().enumerate() {
        let mut line = String::new();
        for (x, c) in row.chars().enumerate() {
            let (x32, y32) = (x as u32, y as u32);
            let mark = if [x32, y32] == ps {
                'P'
            } else if [x32, y32] == ex {
                'X'
            } else if spawn_at.contains_key(&(x32, y32)) {
                'o'
            } else {
                c
            };
            line.push(mark);
        }
        println!("  {line}");
    }
    for ((x, y), e) in &spawn_at {
        println!("  spawn @ ({x},{y}) = {e}");
    }
    println!();
}
