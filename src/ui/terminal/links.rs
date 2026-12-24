//! Links in program output. That text is untrusted, so it follows the rules of
//! links in replies, and a file must exist where the shell has been.
use super::*;
use crate::ui::transcript::{Target, links};

/// The longest address or path that a reply links.
const REACH: i32 = 4096;

#[derive(Clone, PartialEq)]
pub(super) struct Link {
    /// Linear cell offsets, as in `find`.
    pub cells: find::Hit,
    pub target: Target,
}

/// The link under a visible cell. Paths may start at any of `bases`.
pub(super) fn at(
    screen: &mut vt100::Screen,
    (r, c): Cell,
    bases: &[PathBuf],
    roots: &[PathBuf],
) -> Option<Link> {
    let back = screen.scrollback();
    let cols = i32::from(screen.size().1);
    let row = i32::from(r) - back as i32;
    let line = joined(screen, row, REACH / cols + 1);
    screen.set_scrollback(back);
    let cell = row * cols + i32::from(c);
    let byte = (line.cells.iter()).position(|h| (h.start..=h.end).contains(&cell))?;
    let (range, mut target) = links(&line.text, false).find(|(range, _)| range.contains(&byte))?;
    match &mut target {
        Target::Web(_) => {}
        Target::Line(place) => place.path = file(&place.path, bases, roots)?,
        Target::File(_) => return None,
    }
    let cells = find::Hit {
        start: line.cells[range.start].start,
        end: line.cells[range.end - 1].end,
    };
    // A program that draws its own screen may cut a link at the edge.
    let cut = screen.alternate_screen() && (cells.end + 1) % cols == 0;
    (!cut).then_some(Link { cells, target })
}

/// The row and what it wraps to and from, including rows out of view. History
/// has negative rows. A link that `reach` rows cut off is too long anyway.
fn joined(screen: &mut vt100::Screen, row: i32, reach: i32) -> find::Line {
    let visible = |screen: &mut vt100::Screen, n: i32| {
        screen.set_scrollback(n.min(0).unsigned_abs() as usize);
        let r = u16::try_from(n + screen.scrollback() as i32).ok()?;
        (r < screen.size().0).then_some(r)
    };
    let mut first = row;
    while first > row - reach && visible(screen, first - 1).is_some_and(|r| screen.row_wrapped(r)) {
        first -= 1;
    }
    let mut line = find::Line::default();
    for n in first..=row + reach {
        let Some(r) = visible(screen, n) else { break };
        line.add(screen, r, false);
        if !screen.row_wrapped(r) {
            break;
        }
    }
    line
}

/// The only file that the path can mean. The same name in two folders, or one
/// outside the session, is no link rather than a wrong one.
fn file(path: &Path, bases: &[PathBuf], roots: &[PathBuf]) -> Option<PathBuf> {
    let mut found = (bases.iter())
        .filter_map(|base| model::normalise(&base.join(path)).ok())
        .filter(|file| file.is_file());
    let first = found.next()?;
    (found.all(|file| file == first) && roots.iter().any(|dir| first.starts_with(dir)))
        .then_some(first)
}
