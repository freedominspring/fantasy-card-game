//! Resolve a frame's effects together, after the animation systems have emitted
//! their cues and before Bevy opens audio sinks for the frame.
use super::GameAppState;
use bevy::audio::Volume;
use bevy::prelude::*;
use bevy::transform::TransformSystem;
use bevy::ui::UiSystem;
use std::collections::HashMap;

pub(super) fn install(game: &mut App) {
    game.add_systems(
        PostUpdate,
        play.after(UiSystem::Layout)
            .before(TransformSystem::TransformPropagate),
    );
}

// Higher layers get more headroom. A volley gets a swing, a hit and a
// shatter without playing the same impact twelve times.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Layer {
    Interface,
    Card,
    Action,
    Break,
    Cast,
    Attack,
    Block,
    Impact,
    Reward,
    Finale,
}

fn layer(key: &str) -> Layer {
    match key {
        "victory_fanfare" | "defeat_sting" | "draw_chime" => Layer::Finale,
        "booster_open" | "booster_earned" | "level_up" | "trade_complete" => Layer::Reward,
        "damage_combat" | "damage_spell" | "life_loss" => Layer::Impact,
        "block" | "counter" => Layer::Block,
        _ if key.starts_with("attack_") => Layer::Attack,
        _ if key.starts_with("cast_") => Layer::Cast,
        "destroy" => Layer::Break,
        "card_move" | "card_draw" | "discard" | "shuffle" | "tap" | "untap" => Layer::Card,
        "phase_change" | "priority_pass" | "ui_move" | "ui_click" => Layer::Interface,
        _ => Layer::Action,
    }
}

struct Sample {
    handle: Handle<AudioSource>,
    last_played: f64,
    variations: usize,
}

#[derive(Component, Clone, Copy)]
struct Voice {
    layer: Layer,
    gain: f32,
    start: f64,
}

enum Sound<'a> {
    Start(String, &'static [u8]),
    Active(Entity, &'a AudioSink),
}

// Reserve headroom for the strongest/newest hit. Bound both the simultaneous
// transients and the longer tails to keep the mix clear on phone speakers.
const MAX_STARTS: usize = 3;
const LEVELS: [f32; 6] = [1., 0.58, 0.40, 0.28, 0.20, 0.14];
const SPEEDS: [f32; 5] = [1., 0.965, 1.025, 0.985, 1.04];

fn play(
    mut commands: Commands,
    mut state: ResMut<GameAppState>,
    mut assets: ResMut<Assets<AudioSource>>,
    mut samples: Local<HashMap<String, Sample>>,
    playing: Query<(Entity, &Voice, Option<&AudioSink>)>,
    time: Res<Time<Real>>,
) {
    if state.pending_sfx.is_empty() && playing.is_empty() {
        return;
    }
    let state = &mut *state;
    let gain = state.audio_settings.effective_sfx_gain();
    let now = time.elapsed_secs_f64();
    let mut mix: Vec<(Voice, Sound)> = Vec::new();
    for key in state.pending_sfx.drain(..) {
        if gain == 0. {
            continue;
        }
        let layer = layer(&key);
        // Keep simultaneous faction effects and rewards distinct. Collapse
        // incidental sounds like tapping many lands or a burst of menu input.
        if mix.iter().any(|(v, sound)| {
            v.layer == layer
                && (!matches!(layer, Layer::Cast | Layer::Attack | Layer::Reward)
                    || matches!(sound, Sound::Start(other, _) if other == &key))
        }) {
            continue;
        }
        if layer <= Layer::Card
            && samples
                .get(&key)
                .is_some_and(|s| now - s.last_played < 0.05)
        {
            continue;
        }
        if let Some(wav) = state.sfx_bank.wav(&key) {
            mix.push((
                Voice {
                    layer,
                    gain: state.sfx_bank.gain(&key),
                    start: now,
                },
                Sound::Start(key, wav),
            ));
        }
    }
    for (entity, voice, sink) in &playing {
        if let Some(sink) = sink {
            if !sink.empty() {
                mix.push((*voice, Sound::Active(entity, sink)));
            }
        } else {
            // All clips are in memory. No sink by the following frame means
            // no output device was available. Never accumulate silent entities.
            commands.entity(entity).despawn();
        }
    }
    // Reverb from an earlier attack shouldn't bury the next action.
    let foreground =
        |v: &Voice| (now - v.start < 0.25 || v.layer >= Layer::Reward).then_some(v.layer);
    mix.sort_by(|(a, _), (b, _)| {
        foreground(b)
            .cmp(&foreground(a))
            .then_with(|| b.start.total_cmp(&a.start))
    });

    let mut starts = 0;
    let mut rank = 0;
    for (voice, sound) in mix {
        let volume = gain * voice.gain * LEVELS.get(rank).copied().unwrap_or_default();
        match sound {
            Sound::Active(entity, sink) => {
                if volume == 0. {
                    sink.stop();
                    commands.entity(entity).despawn();
                    continue;
                }
                // Duck promptly, then recover gently as other sounds end.
                let current = sink.volume();
                if (current - volume).abs() > 0.001 {
                    let rate = if volume < current { 55. } else { 8. };
                    sink.set_volume(
                        volume + (current - volume) * (-rate * time.delta_secs()).exp(),
                    );
                }
            }
            Sound::Start(key, wav) => {
                if volume == 0. || starts == MAX_STARTS {
                    continue;
                }
                let vary = matches!(
                    key.as_str(),
                    "ui_move"
                        | "ui_click"
                        | "tap"
                        | "untap"
                        | "card_move"
                        | "card_draw"
                        | "land_play"
                        | "enter_play"
                        | "damage_combat"
                        | "block"
                );
                let sample = samples.entry(key).or_insert_with(|| Sample {
                    handle: assets.add(AudioSource { bytes: wav.into() }),
                    last_played: now,
                    variations: 0,
                });
                sample.last_played = now;
                let mut settings = PlaybackSettings::DESPAWN.with_volume(Volume::new(volume));
                if vary {
                    // Keep playback variation independent of the match RNG.
                    settings.speed = SPEEDS[sample.variations];
                    sample.variations = (sample.variations + 1) % SPEEDS.len();
                }
                commands.spawn((AudioPlayer::new(sample.handle.clone()), settings, voice));
                starts += 1;
            }
        }
        rank += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{audio::AudioSettings, layout::DeviceFormFactor};
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    // No audio device. Inspect queued playback before Bevy would open sinks.
    fn app() -> App {
        let mut state = GameAppState::new(DeviceFormFactor::Handheld, 1080, 2400);
        state.audio_settings = AudioSettings {
            master_volume: 0.5,
            sfx_volume: 0.5,
            ..default()
        };
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(state)
            .init_resource::<Assets<AudioSource>>()
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                20,
            )));
        install(&mut app);
        app
    }

    fn frame(app: &mut App, keys: &[&str]) -> Vec<(Layer, AssetId<AudioSource>, PlaybackSettings)> {
        app.world_mut()
            .resource_mut::<GameAppState>()
            .pending_sfx
            .extend(keys.iter().map(|&key| key.to_owned()));
        app.update();
        let world = app.world_mut();
        world
            .query::<(&Voice, &AudioPlayer, &PlaybackSettings)>()
            .iter(world)
            .map(|(voice, player, settings)| (voice.layer, player.0.id(), *settings))
            .collect()
    }

    #[test]
    fn animation_cues_reach_audio_in_the_same_frame() {
        let mut app = app();
        app.add_plugins(TransformPlugin);
        // Use the same ordering as booster reveals, UI layout and Bevy audio.
        app.add_systems(
            PostUpdate,
            (
                (|mut state: ResMut<GameAppState>| state.pending_sfx.push("card_draw".into()))
                    .before(UiSystem::Layout),
                (|| {})
                    .in_set(UiSystem::Layout)
                    .before(TransformSystem::TransformPropagate),
                (|players: Query<&AudioPlayer>| assert_eq!(players.iter().count(), 1))
                    .after(TransformSystem::TransformPropagate),
            ),
        );
        app.update();
    }

    #[test]
    fn bursts_prioritize_impact_and_finale() {
        let mut app = app();
        let mut cues = frame(
            &mut app,
            &[
                "ui_move",
                "tap",
                "phase_change",
                "card_move",
                "attack_frost",
                "damage_combat",
                "damage_combat",
                "block",
                "victory_fanfare",
            ],
        );
        cues.sort_by_key(|(layer, ..)| *layer);
        assert_eq!(cues.len(), 3);
        let bank = &app.world().resource::<GameAppState>().sfx_bank;
        for (i, (layer, key)) in [
            (Layer::Finale, "victory_fanfare"),
            (Layer::Impact, "damage_combat"),
            (Layer::Block, "block"),
        ]
        .into_iter()
        .enumerate()
        {
            let (actual, _, playback) = cues[2 - i];
            assert_eq!(actual, layer);
            assert_eq!(playback.volume.get(), 0.25 * bank.gain(key) * LEVELS[i]);
        }
    }

    #[test]
    fn repeats_reuse_samples_and_ignore_rapid_input() {
        let mut app = app();
        let first = frame(&mut app, &["card_draw", "card_draw"]);
        assert_eq!(first.len(), 1);
        // A missing output device also must not leave queued players behind.
        assert!(frame(&mut app, &["card_draw"]).is_empty());
        assert!(frame(&mut app, &["card_draw"]).is_empty());
        let next = frame(&mut app, &["card_draw"]);
        assert_eq!(first[0].1, next[0].1);
        assert_ne!(first[0].2.speed, next[0].2.speed);
        assert_eq!(app.world().resource::<Assets<AudioSource>>().len(), 1);
    }

    #[test]
    fn muted_effects_are_discarded_and_distinct_factions_survive_a_volley() {
        let mut app = app();
        app.world_mut()
            .resource_mut::<GameAppState>()
            .audio_settings
            .muted = true;
        assert!(frame(&mut app, &["victory_fanfare"]).is_empty());
        app.world_mut()
            .resource_mut::<GameAppState>()
            .audio_settings
            .muted = false;
        assert!(frame(&mut app, &[]).is_empty());
        let cues = frame(&mut app, &["cast_ember", "cast_frost", "cast_ember"]);
        assert_eq!(cues.len(), 2);
        assert_ne!(cues[0].1, cues[1].1);
    }
}
