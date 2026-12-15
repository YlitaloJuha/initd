import CoreGraphics

// Design tokens: every size, radius, type style and duration in the app. Adoption guide:
//
// WHERE THINGS LIVE
//   Tokens.swift (here)      Space, Metric, IconSize, Radius, Stroke, TextStyle, Motion: use these values directly.
//   Core/Swatch.swift        colour values (dark, light). Never use them directly: go through Theme.
//   Theme.swift              Theme.<colour> (NSColor), Color.theme<Colour> (SwiftUI), Theme.font(TextStyle.x),
//                            Theme.attributes(…), .textStyle(…), Theme.reduceMotion, Animation.token(…).
//   Components.swift         FlatButtonStyle / FlatButton, ClaudeMark, CountBadge, StatusDot, Kbd / KbdView,
//                            SectionHeader, ScreenHeader, TextTabs, RowBackground / .flatRow, EmptyState, Hairline,
//                            FlatTextField. BlockLayoutManager.swift: .lineBand, .block, .rule in text views.
//
// WHICH TOKEN FOR WHICH JOB
//   Spacing      Space: 2 4 6 8 12 16 20 24 32 40. Nothing in between.
//   Rows         Metric.rowDense 22 (tree, changes, pins) · row 28 (rich rows, settings) · rowTwoLine 40. Headers 22.
//   Insets       Metric.sidebarInset 12 on both sides of every sidebar row; documents use Metric.readingWidth 720.
//   Type         TextStyle: display 26 (screen titles) · title1/2/3 22/17/15 (documents) · reading 14 (replies,
//                markdown) · body 13 (rows, buttons) · callout 12 · caption 11 (metadata) · label 11 bold caps
//                (section headers only) · micro 10 (badges, keycaps) · code 12.5 · mono 11 (branches, paths).
//   Text colour  text = primary · muted = secondary · faint = timestamps, placeholders, line numbers only.
//                On a selected row, step secondary text up a tier (faint -> muted, muted -> text).
//   Fills        background (documents) · side (sidebar, panes) · raised (composer, popovers, fields) ·
//                control (secondary buttons) · hover · selection · promptFill · codeBackground · accentWash.
//   Icons        Icon("sf.symbol.name") / Icons.image(...): our 16 pt line icons (Core/IconArt.swift) where we have
//                one, the SF Symbol (13 pt regular in the 16 pt box) where not. Chevrons 10 semibold; dots 6 / 8.
//   Tooltips     .tip("Text", action: #selector(…)) in SwiftUI, view.addTip(…) in AppKit: our panel, with the menu
//                command's shortcut as keycaps. Never .help() or toolTip for something with a shortcut.
//                Information (a count, a letter, a mark, a cost) gets a detail popover: .tip(TipDetail, load:) with the
//                words from Core's TipText; `load` runs git off the main thread and fills it in. Text runs: `.tip` attribute.
//   Intents      A button that does something (commit, push, run, send…) gets .intentMotion(.push), or
//                IntentAnimator.play on AppKit; which is which is Core's `Intent`. Navigation never moves.
//   Radii        xs 3 inline code, keycaps · s 4 tags · m 6 buttons, blocks, rows · l 8 cards, popovers · xl 10 palette ·
//                island 8 the conversation and tool windows. They are islands on the frame, Metric.islandGap (6)
//                apart; sidebar row fills are rounded (Radius.m) and stay Metric.rowFillInset in from the edges.
//   Layout       JetBrains Air style: main toolbar (repo, branch, search everywhere, run) on the frame; tool-window
//                strips (Metric.toolStrip) on both edges; the conversation is the centre island, its sessions as tabs
//                along its top (Metric.tabStrip, the reader's tab strip), with one tool window per side around it
//                (project, commit, branches or pull requests left; the editor, pins or browser right; run or problems
//                below). The editor opens with the first file and folds away with the last tab; status bar along the
//                foot.
//   Motion       Motion.<duration> with Animation.token(curve, duration). Check reduce motion: fade instead of move.
//
// RULES
//   - Never write a literal size, padding, radius, colour or duration in a view. Add a token here first.
//   - Never use the accent for links, toggles, focus, navigation, file icons, tabs or "Open". Accent = Claude or
//     "needs you". A Claude action on a secondary button gets an accent `sparkle` glyph, not accent text.
//   - Never use .tint(.themeAccent), NSColor.linkColor, system label colours (.secondary, .tertiary), system red,
//     Divider(), bezelColor or anything that follows the system accent or the key-window state.
//   - Never use system materials, NSVisualEffectView, default NSPopover, Form(.grouped) or system segmented controls.
//   - One primary (accent-filled) button per view. Everything else is secondary or ghost.
//   - Row heights are 22, 28 or 40. Uppercase only through TextStyle.label. Mono only for code, paths, branches,
//     commands, git letters and hashes. Digits that change use monospaced digits.
//   - Never animate hover, selection, typing, user scroll, screen or file swaps, refreshes or theme changes.
//   - Motion only says where something came from or that its state changed: a popover grows out of the control
//     that opened it, a chevron turns, a card rises into its place, a message you send pops in, Glim acts out what
//     Claude is doing and hops when a turn finishes well. Nothing moves for decoration.
//   - A list never reorders under the pointer. A new order (recents, ranking by use) shows the next time it opens.
//   - Panes meet at the frame's gap, not at a border. Inside a pane, one 1 pt line per edge. No boxes inside boxes,
//     no shadows on rows, no left accent bars.
//   - Call Theme.style(textView) on every text view. Once a file uses only tokens, list it in TokenUsageTests.

/// The only spacing values. Use them for padding, stack spacing and gaps.
enum Space {
    static let xxs: CGFloat = 2
    static let xs: CGFloat = 4
    static let s: CGFloat = 6
    static let m: CGFloat = 8
    static let l: CGFloat = 12
    static let xl: CGFloat = 16
    static let xxl: CGFloat = 20
    static let x3: CGFloat = 24
    static let x4: CGFloat = 32
    static let x5: CGFloat = 40
}

/// Fixed sizes of rows, bars, columns and controls.
enum Metric {
    /// Tree, changes, pins, palette section headers, status-bar items.
    static let rowDense: CGFloat = 22
    /// Single-line rich rows, settings rows, suggestion rows.
    static let row: CGFloat = 28
    /// Repo rows and needs-you rows: a name and a second fact.
    static let rowTwoLine: CGFloat = 40
    /// Rows in the Cmd-K palette.
    static let paletteRow: CGFloat = 32

    /// Section headers in the sidebar, panes and documents.
    static let sectionHeader: CGFloat = 22
    static let activityStrip: CGFloat = 32
    static let statusBar: CGFloat = 22
    static let tabStrip: CGFloat = 32
    static let breadcrumb: CGFloat = 22
    /// The narrowest the path under the tabs is shown at; with less room it steps out of the row.
    static let breadcrumbMinimum: CGFloat = 48
    /// The viewer header when there are no tabs, and the browser address bar.
    static let viewerBar: CGFloat = 32
    /// Reader tabs: the narrowest and widest a tab gets, and the close slot at its end.
    static let tabMinWidth: CGFloat = 80
    static let tabMaxWidth: CGFloat = 200
    static let tabCloseSlot: CGFloat = 28
    /// Session tabs above the conversation shrink to this (their titles cut) before one moves into the ⋯ menu:
    /// enough for the icon, a few words and the close slot.
    static let sessionTabMinWidth: CGFloat = 120
    /// How far the pointer moves with the button down before a press becomes a drag (reordering tabs).
    static let dragThreshold: CGFloat = 4
    /// The reader and the conversation each keep at least this width; with less room for both, one shows at a time.
    static let paneMinWidth: CGFloat = 360
    /// The widest the branch name in the status bar runs before it truncates in the middle.
    static let statusBranchMax: CGFloat = 220

    /// Leading and trailing inset of every sidebar and pane row and header.
    static let sidebarInset: CGFloat = 12
    /// The widest a branch name in a sidebar row runs before it truncates in the middle.
    static let sidebarBranch: CGFloat = 96
    /// The least room a branch name gets in a pull request's row; with less it is left out of the row.
    static let rowBranchMin: CGFloat = 40
    /// The widest a tooltip's line runs before it wraps.
    static let tooltipWidth: CGFloat = 320
    /// The tallest the run form's fields grow before they scroll (a command with twenty options).
    static let parameterFieldsMax: CGFloat = 380
    /// How far the frame's mint glow reaches from the top-left corner, as a share of the window's width.
    static let mintGlowReach: CGFloat = 0.55
    /// How far a sidebar row's hover and selection fill stays in from the pane's edges; the fill is rounded.
    static let rowFillInset: CGFloat = 4
    /// The frame between and around the islands.
    static let islandGap: CGFloat = 6
    /// The tool-window strips on the window's left and right edges: their width, and the square of each button.
    static let toolStrip: CGFloat = 40
    static let toolButton: CGFloat = 30
    /// A tool window's header: its title and actions.
    static let toolHeader: CGFloat = 32
    /// The narrowest and widest the left and right tool windows get, and the shortest a bottom one gets.
    static let leftPanelMin: CGFloat = 220
    static let leftPanelMax: CGFloat = 420
    static let rightPanelMin: CGFloat = 320
    static let bottomPanelMin: CGFloat = 120
    /// The size each side's tool window opens at the first time, before the user has dragged it. The right one (the
    /// editor) takes a share of the window, since code wants room beside the conversation.
    static let leftPanelWidth: CGFloat = 264
    static let editorShare: CGFloat = 0.32
    static let bottomPanelHeight: CGFloat = 200
    /// The main toolbar's widgets (repo, branch, run configuration, search everywhere): their height, the widest a
    /// widget's name runs before it truncates, and the search field's width.
    static let toolbarWidget: CGFloat = 26
    static let toolbarWidgetMax: CGFloat = 200
    static let searchEverywhere: CGFloat = 300
    static let treeLeading: CGFloat = 4
    /// Indent per tree level.
    static let indent: CGFloat = 12
    /// Disclosure column; files keep the empty column so icons line up.
    static let twistie: CGFloat = 16
    /// The most folders pinned at the top of the tree as you scroll (VS Code's sticky scroll); never more than a
    /// third of the tree's height.
    static let stickyFolders = 5
    /// Gap from a row icon to its label.
    static let iconGap: CGFloat = 6
    /// Width of the reading column: chat, markdown, pull requests.
    static let readingWidth: CGFloat = 720
    /// The widest a one-line answer field in the conversation runs (a question's "Other…"): about the width of a
    /// short sentence, so it reads as an answer to an option, not a second message box.
    static let answerFieldMax: CGFloat = 420
    /// Minimum space either side of the reading column.
    static let readingMinSide: CGFloat = 24
    /// The name column of a two-column row (a label, then its value).
    static let nameColumn: CGFloat = 168
    /// How far a document row's hover fill reaches past its text, so the text stays on the column edge.
    static let rowOutdent: CGFloat = 8
    /// Text inset of prompt and code blocks; the fill outdents by this much.
    static let blockPadH: CGFloat = 12
    static let blockPadV: CGFloat = 8
    static let codeBlockPad: CGFloat = 12
    /// From the right edge of line numbers to the code.
    static let gutterGap: CGFloat = 20
    /// The merge view's gap between two columns: the curves that join a chunk across them, and its accept arrow.
    static let mergeDivider: CGFloat = 32
    /// The wavy line under a run's error or warning in code: one wave's length, how deep it goes, and how far
    /// under the baseline it runs.
    static let squigglePeriod: CGFloat = 4
    static let squiggleDepth: CGFloat = 1.5
    static let squiggleDrop: CGFloat = 2
    /// A line number column in a list of code lines (the Usages tool window): five digits, right-aligned.
    static let lineNumberColumn: CGFloat = 40
    /// The width of each caret drawn while the editor has several (the system draws a single one itself).
    static let caretWidth: CGFloat = 2

    static let buttonCompact: CGFloat = 24
    static let button: CGFloat = 28
    /// Horizontal padding inside a compact and a regular button.
    static let buttonPadCompact: CGFloat = 8
    static let buttonPad: CGFloat = 12
    static let badge: CGFloat = 16
    /// Horizontal padding inside a count badge.
    static let badgePad: CGFloat = 5
    static let kbd: CGFloat = 16
    /// Horizontal padding inside a keycap.
    static let kbdPad: CGFloat = 4
    /// Hit box of an icon-only action in a header.
    static let headerAction: CGFloat = 20
    /// The Commit tool window's tick boxes: the box, the tick's glyph size and the dash of a partly ticked group.
    static let tickBox: CGFloat = 14
    static let tickGlyph: CGFloat = 9
    static let tickDash: CGFloat = 8
    /// The commit message field: its height empty, and the most it grows before it scrolls.
    static let commitMessageMin: CGFloat = 76
    static let commitMessageMax: CGFloat = 200
    /// Height of a flat text field.
    static let field: CGFloat = 24
    /// The tallest an image pin's preview grows.
    static let pinImage: CGFloat = 120
    /// The tallest a picture on a turn's images card is shown; click it for the whole picture.
    static let turnImage: CGFloat = 180
    /// Within a pixel of the end counts as at the end: streaming keeps following the reader.
    static let pinnedSlack: CGFloat = 24
    /// The widest an empty state's explanation runs.
    static let emptyStateWidth: CGFloat = 360
    /// The first-launch block: a short column, centred.
    static let welcomeWidth: CGFloat = 420
    static let composerMin: CGFloat = 40
    static let composerMax: CGFloat = 168
    static let sendButton: CGFloat = 24
    static let paletteWidth: CGFloat = 600
    /// Rename's field (⇧F6), under the name: room for a long name and the count of its places.
    static let renameWidth: CGFloat = 420
    /// Sheets over the window (the new-session sheet).
    static let sheetWidth: CGFloat = 520
    /// The Settings window: its list of panes, and the smallest it can be made. It opens at a third of the screen's
    /// width and two thirds of its height (`AppDelegate.showSettings`), then keeps the size you give it.
    static let settingsList: CGFloat = 180
    static let settingsMinWidth: CGFloat = 480
    static let settingsMinHeight: CGFloat = 400
    static let paletteField: CGFloat = 48
    static let paletteMaxRows = 9
    static let windowMin = CGSize(width: 720, height: 480)
}

/// Icon sizes. Every row icon sits in a 16 x 16 box.
enum IconSize {
    static let box: CGFloat = 16
    /// SF Symbol point size inside the box, regular weight.
    static let glyph: CGFloat = 13
    /// Monogram tile side (file icons). The letters are cut out of the tile, `monogramLetters` pt heavy rounded:
    /// smaller letters or a pale tile do not read on a 1x display.
    static let monogram: CGFloat = 14
    static let monogramLetters: CGFloat = 8.5
    static let monogramTracking: CGFloat = -0.4
    /// Chevrons, separators, inline marks such as the Claude `sparkle` on a button.
    static let small: CGFloat = 10
    /// Status bar and breadcrumbs.
    static let status: CGFloat = 12
    /// The box of a status-bar `Icon`: our line icons fill it; an SF Symbol in it comes out at `status`.
    static let statusBox: CGFloat = 15
    static let activity: CGFloat = 16
    /// The glyph above an empty state.
    static let empty: CGFloat = 28
    /// Change dots, review dot, the rebase dot.
    static let dot: CGFloat = 6
    /// Waiting and working marks.
    static let stateDot: CGFloat = 8
}

/// Corner radii.
enum Radius {
    /// Inline code, monogram tiles, keycaps.
    static let xs: CGFloat = 3
    /// Command chips, tags, flat fields.
    static let s: CGFloat = 4
    /// Buttons, code and prompt blocks, row hover and selection pills.
    static let m: CGFloat = 6
    /// Cards, popovers, composer, settings groups.
    static let l: CGFloat = 8
    /// The palette panel.
    static let xl: CGFloat = 10
    /// The islands: the editor and each tool window, a rounded card on the frame.
    static let island: CGFloat = 8
    /// A detail popover (a tooltip with more in it): softer than a card, so it reads as a bubble over the work.
    static let bubble: CGFloat = 12
}

/// Line widths.
enum Stroke {
    /// Borders, rules, field outlines, focus rings.
    static let hairline: CGFloat = 1
    /// Rings and spinner arcs.
    static let ring: CGFloat = 1.5
    /// Selected-tab indicator.
    static let indicator: CGFloat = 2
}

/// A type style: size, line height and weight. Build fonts with `Theme.font(_:)` or `.textStyle(_:)`.
struct TextSpec: Equatable {
    enum Weight { case regular, medium, semibold, bold }

    let size: CGFloat
    let lineHeight: CGFloat
    let weight: Weight
    var mono = false
    var tracking: CGFloat = 0
    var uppercase = false

    /// The same style in a different weight, for emphasis inside a style (a repo name in a row: `body.weight(.semibold)`).
    func weight(_ weight: Weight) -> TextSpec {
        TextSpec(size: size, lineHeight: lineHeight, weight: weight, mono: mono, tracking: tracking, uppercase: uppercase)
    }

    /// The same style in the system monospaced font (an address field: `callout.monospaced`).
    var monospaced: TextSpec {
        TextSpec(size: size, lineHeight: lineHeight, weight: weight, mono: true, tracking: tracking, uppercase: uppercase)
    }
}

/// The type scale. Nothing else is allowed.
/// How solid the see-through surfaces are. Only the window's frame is see-through; the islands stay solid.
enum Opacity {
    /// The frosted frame over the window's blur: enough of the desktop's colour comes through to read as glass,
    /// little enough that the islands keep their contrast against it.
    static let frameGlassDark: CGFloat = 0.6
    static let frameGlassLight: CGFloat = 0.55
    /// The mint glow at its strongest, in the frame's top-left corner; it fades to nothing.
    static let mintGlowDark: CGFloat = 0.32
    static let mintGlowLight: CGFloat = 0.26
    /// The search field's see-through edge on the frame (`Theme.quietBorder`).
    static let quietEdgeDark: CGFloat = 0.09
    static let quietEdgeLight: CGFloat = 0.10
}

enum TextStyle {
    /// Screen titles: Pull requests.
    static let display = TextSpec(size: 26, lineHeight: 32, weight: .semibold)
    /// Document H1, empty-state titles on large panes.
    static let title1 = TextSpec(size: 22, lineHeight: 28, weight: .semibold)
    /// Document H2.
    static let title2 = TextSpec(size: 17, lineHeight: 22, weight: .semibold)
    /// Document H3, card titles, empty-state titles.
    static let title3 = TextSpec(size: 15, lineHeight: 20, weight: .semibold)
    /// Claude's replies, rendered markdown, the composer, screen subtitles.
    static let reading = TextSpec(size: 14, lineHeight: 22, weight: .regular)
    /// Replies when the serif option is on.
    static let readingSerif = TextSpec(size: 15, lineHeight: 23, weight: .regular)
    /// The user's message.
    static let prompt = TextSpec(size: 14, lineHeight: 22, weight: .medium)
    /// Rows, buttons, lists: the default UI text.
    static let body = TextSpec(size: 13, lineHeight: 18, weight: .regular)
    /// Status bar, breadcrumbs, notes, compact buttons.
    static let callout = TextSpec(size: 12, lineHeight: 16, weight: .regular)
    /// Metadata and timestamps.
    static let caption = TextSpec(size: 11, lineHeight: 14, weight: .regular)
    /// Section headers only.
    static let label = TextSpec(size: 11, lineHeight: 14, weight: .bold, tracking: 0.3, uppercase: true)
    /// Badges and keycaps (with monospaced digits).
    static let micro = TextSpec(size: 10, lineHeight: 13, weight: .semibold)
    /// Code in the viewer and in code blocks. `Theme.codeFont` honours the user's code font.
    static let code = TextSpec(size: 12.5, lineHeight: 18, weight: .regular, mono: true)
    /// Branches, paths, tool names, line numbers.
    static let mono = TextSpec(size: 11, lineHeight: 14, weight: .regular, mono: true)
    /// Git status letters.
    static let monoStrong = TextSpec(size: 11, lineHeight: 14, weight: .semibold, mono: true)
}

/// Durations (seconds) and curves. Turn them into animations with `Animation.token(_:_:)` or `Theme.timing(_:)`.
enum Motion {
    /// A cubic Bézier timing curve.
    struct Curve: Equatable {
        let x1, y1, x2, y2: Double
    }

    /// Expand and collapse, list changes.
    static let standard = Curve(x1: 0.2, y1: 0, x2: 0, y2: 1)
    /// Overlays opening.
    static let enter = Curve(x1: 0.22, y1: 1, x2: 0.36, y2: 1)
    static let easeOut = Curve(x1: 0, y1: 0, x2: 0.58, y2: 1)
    static let easeIn = Curve(x1: 0.42, y1: 0, x2: 1, y2: 1)
    static let easeInOut = Curve(x1: 0.42, y1: 0, x2: 0.58, y2: 1)

    /// Hover and selection fills: instant, always.
    static let hover = 0.0
    /// Row actions and indent guides appearing: opacity, linear.
    static let reveal = 0.10
    /// Chevron rotation: easeOut.
    static let disclosure = 0.12
    /// Status-bar item colour: easeOut.
    static let statusChange = 0.15
    /// Steps group, list insert and remove: standard.
    static let expand = 0.18
    /// Sidebar and right pane collapsing: easeInOut.
    static let pane = 0.20
    /// Permission card, jump-to-latest: easeOut, rise and fade.
    static let cardIn = 0.20
    /// Card fading out: easeIn.
    static let cardOut = 0.12
    /// Palette and popovers opening: enter, scale and fade.
    static let overlayIn = 0.16
    /// Overlays fading out: easeIn.
    static let overlayOut = 0.10
    /// The working spinner: one turn, linear, looping.
    static let spin = 1.0
    /// The waiting dot: opacity 1 -> 0.35 -> 1, easeInOut, looping.
    static let pulse = 2.0
    /// The "Working" sweep: linear, looping.
    static let shimmer = 2.0
    /// How long the line you jumped to stays marked in the reader. It goes at once, without fading.
    static let lineMark = 1.5
    /// The wait before the first tooltip: long enough that passing over an icon shows nothing, short enough that
    /// resting on it does. Ours count it from the pointer resting, then dwell, linger and relax by `TooltipTiming`;
    /// AppKit's own tooltips get the same first wait (`NSInitialToolTipDelay`).
    static let tooltipDelay = TooltipTiming.windUp
    /// A tooltip fading in when it opens cold, a touch slower than an overlay so it reads as arriving. Moving on to
    /// the next control's tooltip while warm swaps it at once, without fading again.
    static let tooltipIn = 0.32
    /// Moving on to the next control while warm: the bubble glides and resizes to it (easeOut) and the words
    /// cross-fade, so it reads as one tooltip following the pointer.
    static let tooltipMove = 0.16
    /// How far a card rises as it appears.
    static let rise: CGFloat = 8
    /// The scale an overlay starts from.
    static let overlayScale: CGFloat = 0.98
    /// The lowest opacity of the waiting pulse.
    static let pulseLow = 0.35
    /// A message you sent pops into the conversation: it grows from this scale with a little overshoot (a spring
    /// with this damping), so it reads as leaving your hands. With Reduce Motion it only fades in.
    static let sentScale: CGFloat = 0.9
    static let sentDamping: CGFloat = 11
    static let sentStiffness: CGFloat = 260
    /// How long it takes to become fully visible.
    static let sentFade = 0.12

    // Intent buttons (`IntentMotion` in Core says which button gets which). Played once on the press; Reduce Motion
    // stills them all. Navigation and disclosure never move.
    /// The whole round trip of a press's motion: out and back.
    static let intent = 0.32
    /// The bubbly pop: the button shrinks to `intentPress`, then springs past full size to `intentPop` and settles.
    static let intentPress: CGFloat = 0.9
    static let intentPop: CGFloat = 1.08
    /// How far an icon travels in its motion (the push arrow lifting, ▶ nudging forward, send flying up), in points.
    static let intentTravel: CGFloat = 3
    /// Send flies further: the message leaves.
    static let intentFly: CGFloat = 6
    /// A failure shakes side to side this far, `shakeCount` times, over `shake`.
    static let shake = 0.36
    static let shakeTravel: CGFloat = 4
    static let shakeCount = 3
    /// The spring of the pop's settle.
    static let intentDamping: CGFloat = 9
    static let intentStiffness: CGFloat = 320
}
