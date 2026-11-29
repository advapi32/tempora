//! The day's sessions: focus grouped into sessions of one app with brief switches away folded
//! in, and mixed sessions of sustained switching. The quick switches between sessions and the
//! breaks are not sessions; the lane shows them.

use std::collections::HashMap;
use std::ops::Range;

use super::{MINUTE, clip};
use tempora::storage::{TimelineEntry, TimelineKind};

/// Focus shorter than this is brief: a return to the app within this long of leaving it keeps
/// its session going, and unknown time this short between two stretches of one app is bridged.
pub(super) const BRIEF_MS: i64 = 2 * MINUTE;

/// A session of one app at least this long always stands alone. Shorter sessions and the brief
/// stretches around them that add up to at least this long, with enough switching, become one
/// mixed session.
const SETTLED_MS: i64 = 5 * MINUTE;

/// The fewest stretches a mixed session is made of.
const MIXED_STRETCHES: usize = 6;

/// A run of focus on one app, or on the desktop when `key` is `None`. It spans any brief unknown
/// time inside it, which `focused_ms` leaves out.
struct Stretch {
    start_ms: i64,
    end_ms: i64,
    focused_ms: i64,
    key: Option<String>,
    name: String,
}

/// The time one app was in front during a session.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct AppTime {
    pub key: Option<String>,
    pub name: String,
    pub ms: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Session {
    pub start_ms: i64,
    pub end_ms: i64,
    /// Observed focus per app, most first, ties in order of first appearance. A session of one
    /// app lists that app first whatever its time.
    pub apps: Vec<AppTime>,
    /// For a session of one app, the stretches of other apps it was interrupted by; for a mixed
    /// session, every stretch in it.
    pub switches: usize,
    /// Switching between apps with none of them settled, rather than one app's session.
    pub mixed: bool,
}

impl Session {
    /// The session's app, or for a mixed session the app with the most time in it.
    pub fn app(&self) -> &AppTime {
        &self.apps[0]
    }

    pub fn span(&self) -> (i64, i64) {
        (self.start_ms, self.end_ms)
    }
}

/// The sessions in the focus clipped to `window`, in time order. Idle and unknown entries are
/// dropped; a pause or gap ends whatever session it falls in.
pub(super) fn group_sessions(
    timeline: &[TimelineEntry],
    window: (i64, i64),
    names: &HashMap<&str, &str>,
) -> Vec<Session> {
    let mut sessions = Vec::new();
    let mut stretches: Vec<Stretch> = Vec::new();
    for entry in timeline {
        let Some((start_ms, end_ms)) = clip(entry.start_ms, entry.end_ms, window) else {
            continue;
        };
        let (key, name) = match &entry.kind {
            TimelineKind::Focus(key) => {
                let name = names.get(key.as_str()).copied().unwrap_or("App");
                (Some(key.as_str()), name)
            }
            TimelineKind::Desktop => (None, "Desktop"),
            TimelineKind::Paused | TimelineKind::Gap => {
                group(&std::mem::take(&mut stretches), &mut sessions);
                continue;
            }
            TimelineKind::Unknown | TimelineKind::Idle => continue,
        };
        match stretches.last_mut() {
            // The same app again after no more than brief unknown time continues its stretch;
            // the unknown time isn't counted as the app's.
            Some(last) if last.key.as_deref() == key && start_ms - last.end_ms < BRIEF_MS => {
                last.end_ms = end_ms;
                last.focused_ms += end_ms - start_ms;
            }
            _ => stretches.push(Stretch {
                start_ms,
                end_ms,
                focused_ms: end_ms - start_ms,
                key: key.map(str::to_owned),
                name: name.to_owned(),
            }),
        }
    }
    group(&stretches, &mut sessions);
    sessions
}

/// Stretches between two breaks, as one app's session or as loose brief stretches.
enum Part {
    Session(Range<usize>),
    Loose(Range<usize>),
}

impl Part {
    fn range(&self) -> &Range<usize> {
        match self {
            Self::Session(range) | Self::Loose(range) => range,
        }
    }
}

/// The sessions in the stretches between two breaks. Each stretch of at least `BRIEF_MS` starts
/// a session of its app, which goes on through every return to the app within `BRIEF_MS` of
/// leaving it. Brief stretches outside every session are loose.
fn group(stretches: &[Stretch], sessions: &mut Vec<Session>) {
    let mut parts: Vec<Part> = Vec::new();
    let mut index = 0;
    while index < stretches.len() {
        if stretches[index].end_ms - stretches[index].start_ms < BRIEF_MS {
            match parts.last_mut() {
                Some(Part::Loose(range)) => range.end = index + 1,
                _ => parts.push(Part::Loose(index..index + 1)),
            }
            index += 1;
            continue;
        }
        let key = &stretches[index].key;
        let mut end = index + 1;
        loop {
            let left = stretches[end - 1].end_ms;
            let back = stretches[end..]
                .iter()
                .take_while(|stretch| stretch.start_ms - left < BRIEF_MS)
                .position(|stretch| &stretch.key == key);
            match back {
                Some(offset) => end += offset + 1,
                None => break,
            }
        }
        parts.push(Part::Session(index..end));
        index = end;
    }
    // Settled sessions stand alone; whatever lies between them is settled as a whole.
    let mut unsettled = Vec::new();
    for part in parts {
        match part {
            Part::Session(range) if span(&stretches[range.clone()]) >= SETTLED_MS => {
                settle(stretches, std::mem::take(&mut unsettled), sessions);
                sessions.push(app_session(&stretches[range]));
            }
            part => unsettled.push(part),
        }
    }
    settle(stretches, unsettled, sessions);
}

/// The sessions in consecutive parts between settled sessions: one mixed session when they span
/// at least `SETTLED_MS` with at least `MIXED_STRETCHES` stretches, else each app's session as it
/// is. Loose stretches outside a mixed session are no session at all.
fn settle(stretches: &[Stretch], parts: Vec<Part>, sessions: &mut Vec<Session>) {
    let (Some(first), Some(last)) = (parts.first(), parts.last()) else {
        return;
    };
    let run = &stretches[first.range().start..last.range().end];
    if span(run) >= SETTLED_MS && run.len() >= MIXED_STRETCHES {
        sessions.push(Session {
            start_ms: run[0].start_ms,
            end_ms: run[run.len() - 1].end_ms,
            apps: app_times(run),
            switches: run.len(),
            mixed: true,
        });
        return;
    }
    for part in parts {
        if let Part::Session(range) = part {
            sessions.push(app_session(&stretches[range]));
        }
    }
}

/// From the first stretch's start to the last one's end. Callers pass at least one stretch.
fn span(run: &[Stretch]) -> i64 {
    run[run.len() - 1].end_ms - run[0].start_ms
}

/// One app's session. Its first stretch is the app's.
fn app_session(run: &[Stretch]) -> Session {
    let key = &run[0].key;
    let mut apps = app_times(run);
    if let Some(at) = apps.iter().position(|app| &app.key == key) {
        let app = apps.remove(at);
        apps.insert(0, app);
    }
    Session {
        start_ms: run[0].start_ms,
        end_ms: run[run.len() - 1].end_ms,
        apps,
        switches: run.iter().filter(|stretch| &stretch.key != key).count(),
        mixed: false,
    }
}

/// Observed focus per app in a run, most first, ties in order of first appearance.
fn app_times(run: &[Stretch]) -> Vec<AppTime> {
    let mut apps: Vec<AppTime> = Vec::new();
    for stretch in run {
        match apps.iter_mut().find(|app| app.key == stretch.key) {
            Some(app) => app.ms += stretch.focused_ms,
            None => apps.push(AppTime {
                key: stretch.key.clone(),
                name: stretch.name.clone(),
                ms: stretch.focused_ms,
            }),
        }
    }
    // Stable, so a tie keeps the app that appeared first.
    apps.sort_by_key(|app| std::cmp::Reverse(app.ms));
    apps
}

/// The longest session of one app, the first of equals.
pub(super) fn longest(sessions: &[Session]) -> Option<&Session> {
    sessions
        .iter()
        .filter(|session| !session.mixed)
        .rev()
        // `max_by_key` keeps the last of equals; reversed, that is the first.
        .max_by_key(|session| session.end_ms - session.start_ms)
}

#[cfg(test)]
mod tests {
    use super::super::{HOUR, example_app_names};
    use super::*;

    const SECOND: i64 = 1_000;

    fn timeline(entries: Vec<(i64, i64, TimelineKind)>) -> Vec<TimelineEntry> {
        entries
            .into_iter()
            .map(|(start_ms, end_ms, kind)| TimelineEntry {
                start_ms,
                end_ms,
                kind,
            })
            .collect()
    }

    fn focus(key: &str) -> TimelineKind {
        TimelineKind::Focus(key.into())
    }

    /// Back-to-back focus entries starting at `from`: (app, length) pairs.
    fn run(from: i64, spans: &[(&str, i64)]) -> Vec<(i64, i64, TimelineKind)> {
        let mut at = from;
        spans
            .iter()
            .map(|&(key, length)| {
                let entry = (at, at + length, focus(key));
                at += length;
                entry
            })
            .collect()
    }

    /// `count` back-to-back stretches of `length`, alternating brave and Spotify.
    fn jitter(count: usize, length: i64) -> Vec<(&'static str, i64)> {
        ["brave", "spotify"]
            .into_iter()
            .cycle()
            .take(count)
            .map(|key| (key, length))
            .collect()
    }

    /// The sessions in a timeline over the first two hours.
    fn sessions(entries: Vec<(i64, i64, TimelineKind)>) -> Vec<Session> {
        group_sessions(&timeline(entries), (0, 2 * HOUR), &example_app_names())
    }

    /// Each session as its app's name, or "mixed".
    fn kinds(sessions: &[Session]) -> Vec<String> {
        sessions
            .iter()
            .map(|session| {
                if session.mixed {
                    "mixed".into()
                } else {
                    session.app().name.clone()
                }
            })
            .collect()
    }

    /// (name, ms) per app.
    fn times(session: &Session) -> Vec<(&str, i64)> {
        session
            .apps
            .iter()
            .map(|app| (app.name.as_str(), app.ms))
            .collect()
    }

    #[test]
    fn a_brief_unknown_blip_is_bridged_but_not_counted() {
        let sessions = sessions(vec![
            (0, 10 * MINUTE, focus("brave")),
            (
                10 * MINUTE,
                10 * MINUTE + 30 * SECOND,
                TimelineKind::Unknown,
            ),
            (10 * MINUTE + 30 * SECOND, 20 * MINUTE, focus("brave")),
        ]);
        assert_eq!(kinds(&sessions), ["brave"]);
        assert_eq!(sessions[0].span(), (0, 20 * MINUTE));
        assert_eq!(times(&sessions[0]), [("brave", 20 * MINUTE - 30 * SECOND)]);
        assert_eq!(sessions[0].switches, 0);
    }

    #[test]
    fn long_unknown_time_ends_the_session_instead_of_counting_as_the_app() {
        let sessions = sessions(vec![
            (0, 10 * MINUTE, focus("steam")),
            (10 * MINUTE, 70 * MINUTE, TimelineKind::Unknown),
            (70 * MINUTE, 80 * MINUTE, focus("steam")),
        ]);
        assert_eq!(kinds(&sessions), ["Steam", "Steam"]);
        assert_eq!(sessions[0].span(), (0, 10 * MINUTE));
        assert_eq!(times(&sessions[1]), [("Steam", 10 * MINUTE)]);
        // A minute either side of an hour of unknown is no session at all.
        let blips = self::sessions(vec![
            (0, MINUTE, focus("steam")),
            (MINUTE, 61 * MINUTE, TimelineKind::Unknown),
            (61 * MINUTE, 62 * MINUTE, focus("steam")),
        ]);
        assert!(blips.is_empty(), "{blips:?}");
    }

    #[test]
    fn brief_switches_away_fold_into_the_session() {
        let sessions = sessions(run(
            0,
            &[
                ("steam", 10 * MINUTE),
                ("vesktop", 30 * SECOND),
                ("brave", 40 * SECOND),
                ("steam", 10 * MINUTE),
                ("vesktop", 20 * SECOND),
                ("steam", 30 * SECOND),
            ],
        ));
        assert_eq!(kinds(&sessions), ["Steam"]);
        assert_eq!(sessions[0].span(), (0, 22 * MINUTE));
        assert_eq!(sessions[0].switches, 3);
        assert_eq!(
            times(&sessions[0]),
            [
                ("Steam", 20 * MINUTE + 30 * SECOND),
                ("vesktop", 50 * SECOND),
                ("brave", 40 * SECOND),
            ]
        );
    }

    #[test]
    fn two_minutes_away_ends_the_session() {
        // Away for 2 minutes in one app, then in three: neither return keeps the session, and
        // the three brief switches between sessions are no session of their own.
        let sessions = sessions(run(
            0,
            &[
                ("steam", 10 * MINUTE),
                ("vesktop", 2 * MINUTE),
                ("steam", 10 * MINUTE),
                ("vesktop", 50 * SECOND),
                ("brave", 50 * SECOND),
                ("spotify", 20 * SECOND),
                ("steam", 10 * MINUTE),
            ],
        ));
        assert_eq!(kinds(&sessions), ["Steam", "vesktop", "Steam", "Steam"]);
    }

    #[test]
    fn sustained_switching_is_one_mixed_session() {
        // Twenty 20-second stretches: 6m 40s of switching.
        let switching: Vec<(&str, i64)> = ["vesktop", "brave", "vesktop", "spotify"]
            .into_iter()
            .cycle()
            .take(20)
            .map(|key| (key, 20 * SECOND))
            .collect();
        let sessions = sessions(run(0, &switching));
        assert_eq!(kinds(&sessions), ["mixed"]);
        assert_eq!(sessions[0].span(), (0, 400 * SECOND));
        assert_eq!(sessions[0].switches, 20);
        let apps: Vec<&str> = times(&sessions[0])
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(apps, ["vesktop", "brave", "Spotify"]);
    }

    #[test]
    fn a_short_session_inside_switching_joins_the_mixed_session() {
        let mut spans = jitter(8, 15 * SECOND);
        spans.push(("vesktop", 3 * MINUTE));
        spans.extend(jitter(8, 15 * SECOND));
        let sessions = sessions(run(0, &spans));
        assert_eq!(kinds(&sessions), ["mixed"]);
        assert_eq!(sessions[0].app().name, "vesktop", "most time first");
    }

    #[test]
    fn a_settled_session_is_never_part_of_a_mixed_one() {
        let mut entries = run(0, &jitter(10, 20 * SECOND));
        entries.extend(run(200 * SECOND, &[("steam", 5 * MINUTE)]));
        entries.extend(run(500 * SECOND, &jitter(10, 20 * SECOND)));
        // Each side is 3m 20s of switching: too short to be mixed on its own.
        assert_eq!(kinds(&sessions(entries)), ["Steam"]);
    }

    #[test]
    fn short_sessions_without_switching_stay_apart() {
        let sessions = sessions(run(
            0,
            &[
                ("steam", 30 * MINUTE),
                ("vesktop", 3 * MINUTE),
                ("brave", 3 * MINUTE),
                ("steam", 30 * MINUTE),
            ],
        ));
        assert_eq!(kinds(&sessions), ["Steam", "vesktop", "brave", "Steam"]);
    }

    #[test]
    fn a_pause_or_gap_ends_a_session() {
        let sessions = sessions(vec![
            (0, 5 * MINUTE, focus("steam")),
            (5 * MINUTE, 6 * MINUTE, TimelineKind::Paused),
            (6 * MINUTE, 11 * MINUTE, focus("steam")),
            (11 * MINUTE, 12 * MINUTE, TimelineKind::Gap),
            (12 * MINUTE, 17 * MINUTE, focus("steam")),
        ]);
        assert_eq!(kinds(&sessions), ["Steam", "Steam", "Steam"]);
        let starts: Vec<i64> = sessions.iter().map(|session| session.start_ms).collect();
        assert_eq!(starts, [0, 6 * MINUTE, 12 * MINUTE]);
    }

    #[test]
    fn only_focus_inside_the_window_counts_clipped_to_it() {
        let sessions = group_sessions(
            &timeline(vec![
                (0, 5 * MINUTE, focus("brave")),
                (5 * MINUTE, 15 * MINUTE, focus("vesktop")),
                (25 * MINUTE, 30 * MINUTE, focus("steam")),
            ]),
            (10 * MINUTE, 20 * MINUTE),
            &example_app_names(),
        );
        assert_eq!(kinds(&sessions), ["vesktop"]);
        assert_eq!(sessions[0].span(), (10 * MINUTE, 15 * MINUTE));
    }

    #[test]
    fn the_longest_session_is_one_apps_and_the_first_of_equals() {
        let mut entries = run(0, &[("steam", 10 * MINUTE), ("brave", 12 * MINUTE)]);
        let switching: Vec<(&str, i64)> = ["vesktop", "spotify"]
            .into_iter()
            .cycle()
            .take(60)
            .map(|key| (key, 20 * SECOND))
            .collect();
        entries.extend(run(22 * MINUTE, &switching));
        entries.extend(run(42 * MINUTE, &[("steam", 12 * MINUTE)]));
        let sessions = sessions(entries);
        assert_eq!(kinds(&sessions), ["Steam", "brave", "mixed", "Steam"]);
        assert_eq!(
            longest(&sessions),
            Some(&sessions[1]),
            "the 20 minute mix doesn't count"
        );
        assert_eq!(longest(&[]), None);
    }
}
