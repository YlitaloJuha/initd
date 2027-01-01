//! The pointer of an agent above a page. It is a view beside the web view and
//! not in it, so the page has no way to notice, cover, move or fake it, and a
//! picture of the page does not have it.
use super::*;
use crate::ui::webview::Pointer;
use objc2_app_kit::{
    NSBezierPath, NSColor, NSFont, NSFontAttributeName, NSForegroundColorAttributeName,
    NSLineJoinStyle, NSStringDrawing as _, NSWindowOrderingMode,
};

/// The view that moves: room for the ring on all sides of the tip, and for the
/// name on either side.
const REACH: NSSize = NSSize::new(280., 80.);
const TIP: NSPoint = NSPoint::new(140., 26.);
const RING: f64 = 18.;

define_class!(
    // As large as the page, so it cuts off what would reach outside.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[name = "InitdPointerPane"]
    struct Pane;

    impl Pane {
        /// Every click, scroll and drag goes to the page below.
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, _: NSPoint) -> *mut NSView {
            ptr::null_mut()
        }
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            false
        }
    }
);
#[derive(Default)]
struct Look {
    pointer: Cell<Option<Pointer>>,
    /// The name stands to the left, because the edge of the page is near.
    left: Cell<bool>,
}
define_class!(
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[name = "InitdPointer"]
    #[ivars = Look]
    struct Mark;

    impl Mark {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _: NSRect) {
            let look = self.ivars();
            if let Some(pointer) = look.pointer.get() {
                draw(&pointer, look.left.get());
            }
        }
    }
);

pub(super) struct Cursor {
    pane: Retained<Pane>,
    mark: Retained<Mark>,
}
impl Cursor {
    fn above(view: &WKWebView, parent: &NSView, mtm: MainThreadMarker) -> Self {
        let pane = Pane::alloc(mtm).set_ivars(());
        let mark = Mark::alloc(mtm).set_ivars(Look::default());
        let size = NSRect::new(NSPoint::new(0., 0.), REACH);
        // SAFETY: the designated initialiser of NSView, on the main thread.
        let (pane, mark): (Retained<Pane>, Retained<Mark>) = unsafe {
            (
                msg_send![super(pane), initWithFrame: view.frame()],
                msg_send![super(mark), initWithFrame: size],
            )
        };
        pane.setClipsToBounds(true);
        // SAFETY: every NSView has this. The bar already says it in words.
        unsafe {
            let _: () = msg_send![&pane, setAccessibilityElement: false];
            let _: () = msg_send![&pane, setAccessibilityHidden: true];
            let _: () = msg_send![&mark, setAccessibilityHidden: true];
        }
        pane.addSubview(&mark);
        parent.addSubview_positioned_relativeTo(&pane, NSWindowOrderingMode::Above, Some(view));
        Self { pane, mark }
    }
    fn show(&self, view: &WKWebView, pointer: Pointer) {
        let frame = view.frame();
        if self.pane.frame() != frame {
            self.pane.setFrame(frame);
        }
        let part = |part: f32, whole: f64| f64::from(part.clamp(0., 1.)) * whole;
        let tip = NSPoint::new(
            part(pointer.at[0], frame.size.width),
            part(pointer.at[1], frame.size.height),
        );
        self.mark
            .setFrameOrigin(NSPoint::new(tip.x - TIP.x, tip.y - TIP.y));
        let look = self.mark.ivars();
        let left = tip.x + 90. > frame.size.width && tip.x > frame.size.width / 2.;
        let drawn = |p: Pointer| (p.ink, p.name, p.ring);
        let old = look.pointer.replace(Some(pointer));
        if look.left.replace(left) != left || old.map(drawn) != Some(drawn(pointer)) {
            self.mark.setNeedsDisplay(true);
        }
        if self.pane.isHidden() {
            self.pane.setHidden(false);
        }
    }
}
#[cfg(debug_assertions)]
impl Cursor {
    pub(super) fn pane(&self) -> &NSView {
        &self.pane
    }
    /// What it draws, for the check of the hidden view.
    pub(super) fn png(&self) -> Option<Vec<u8>> {
        let area = self.pane.bounds();
        let pixels = self.pane.bitmapImageRepForCachingDisplayInRect(area)?;
        self.pane.cacheDisplayInRect_toBitmapImageRep(area, &pixels);
        // SAFETY: no properties are needed for a PNG.
        let data = unsafe {
            pixels.representationUsingType_properties(
                NSBitmapImageFileType::PNG,
                &NSDictionary::new(),
            )
        };
        data.map(|data| data.to_vec())
    }
}
impl Drop for Cursor {
    fn drop(&mut self) {
        self.pane.removeFromSuperview();
    }
}

impl WebView {
    /// Where the agent's pointer is above the page on show, if it is there.
    pub(in crate::ui) fn cursor(&self, pointer: Option<Pointer>) {
        let mut cursor = self.cursor.borrow_mut();
        let Some(pointer) = pointer.filter(|_| !self.view.isHidden()) else {
            cursor.take();
            return;
        };
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        cursor
            .get_or_insert_with(|| Cursor::above(&self.view, &self.parent, mtm))
            .show(&self.view, pointer);
    }
}

fn color([r, g, b]: [u8; 3], alpha: f64) -> Retained<NSColor> {
    let part = |n: u8| f64::from(n) / 255.;
    NSColor::colorWithSRGBRed_green_blue_alpha(part(r), part(g), part(b), alpha)
}

/// An edge in the opposite shade, so that it stands out on any page.
fn edge([r, g, b]: [u8; 3]) -> [u8; 3] {
    let light = 0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b);
    if light > 160. { [20; 3] } else { [255; 3] }
}

fn draw(pointer: &Pointer, left: bool) {
    let (ink, edge) = (color(pointer.ink, 1.), edge(pointer.ink));
    if let Some(ring) = pointer.ring.map(f64::from) {
        let wide = 5. + (RING - 5.) * ring;
        let area = NSRect::new(
            NSPoint::new(TIP.x - wide, TIP.y - wide),
            NSSize::new(2. * wide, 2. * wide),
        );
        let circle = NSBezierPath::bezierPathWithOvalInRect(area);
        let faint = 1. - 0.8 * ring;
        for (line, shade) in [(4.5, edge), (2.5, pointer.ink)] {
            circle.setLineWidth(line);
            color(shade, faint).set();
            circle.stroke();
        }
    }
    let arrow = NSBezierPath::bezierPath();
    let corners = [
        (0., 0.),
        (0., 17.),
        (4.4, 13.2),
        (7.3, 19.6),
        (10.3, 18.3),
        (7.5, 12.),
        (13.2, 11.6),
    ];
    for (n, (x, y)) in corners.into_iter().enumerate() {
        let at = NSPoint::new(TIP.x + x, TIP.y + y);
        if n == 0 {
            arrow.moveToPoint(at);
        } else {
            arrow.lineToPoint(at);
        }
    }
    arrow.closePath();
    arrow.setLineJoinStyle(NSLineJoinStyle::Round);
    arrow.setLineWidth(3.);
    color(edge, 1.).set();
    arrow.stroke();
    ink.set();
    arrow.fill();

    let name = NSString::from_str(pointer.name);
    let (font, on) = (NSFont::boldSystemFontOfSize(11.), color(edge, 1.));
    // SAFETY: these attributes take a font and a colour.
    unsafe {
        let words = NSDictionary::from_slices::<NSString>(
            &[NSFontAttributeName, NSForegroundColorAttributeName],
            &[font.as_ref() as &AnyObject, on.as_ref()],
        );
        let size = name.sizeWithAttributes(Some(&words));
        let wide = size.width.ceil() + 12.;
        let x = if left { TIP.x - wide - 4. } else { TIP.x + 14. };
        let area = NSRect::new(
            NSPoint::new(x, TIP.y + 17.),
            NSSize::new(wide, size.height.ceil() + 4.),
        );
        let tag = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(area, 6., 6.);
        tag.setLineWidth(2.);
        color(edge, 1.).set();
        tag.stroke();
        ink.set();
        tag.fill();
        let at = NSPoint::new(area.origin.x + 6., area.origin.y + 2.);
        name.drawAtPoint_withAttributes(at, Some(&words));
    }
}
