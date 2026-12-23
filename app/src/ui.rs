//! The parts that every window of ODM is made of.
use std::{
    rc::Rc,
    sync::{Arc, LazyLock},
    time::Duration,
};

use gpui_kit::{
    Animation, AnimationExt, AnyElement, AnyView, App, Context, Div, Entity, FontWeight, Hsla,
    Image, ImageFormat, MouseDownEvent, Pixels, Point, Render, SharedString, Stateful, Svg, Window,
    WindowControlArea, anchored,
    component::{
        ActiveTheme,
        input::{Input, InputState},
    },
    deferred, div, hsla,
    prelude::*,
    px, relative, svg,
};

use odm_core::{Status, View};

use crate::{
    format::percent,
    theme::{Theme, mix, parse},
};

pub const FONT: &str = if cfg!(windows) {
    "Segoe UI"
} else {
    ".SystemUIFont"
};

pub static LOGO: LazyLock<Arc<Image>> = LazyLock::new(|| {
    let png = include_bytes!("../../assets/icon-small.png");
    Arc::new(Image::from_bytes(ImageFormat::Png, png.to_vec()))
});

pub fn icon(name: &str, size: f32, color: Hsla) -> Svg {
    svg()
        .path(format!("odm/{name}"))
        .size(px(size))
        .flex_none()
        .text_color(color)
}

pub fn row() -> Div {
    div().flex().items_center()
}

pub fn column() -> Div {
    div().flex().flex_col()
}

/// The text fields come from a library with colours of its own.
pub fn theme_of_inputs(t: &Theme, cx: &mut App) {
    use gpui_kit::component::{Theme as Library, ThemeMode};
    if cx.theme().is_dark() != t.dark {
        Library::change(
            if t.dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            None,
            cx,
        );
    }
    let t = *t;
    Library::update(cx, move |theme| {
        // the library also fills the whole window with this one, which would hide Mica
        theme.colors.background = gpui_kit::transparent_black();
        theme.colors.foreground = t.text;
        theme.colors.muted_foreground = t.text_2;
        theme.colors.caret = t.text;
        theme.colors.selection = t.accent.opacity(0.35);
        theme.colors.scrollbar_thumb = t.text_3.opacity(0.5 * t.text_3.a);
        theme.colors.scrollbar_thumb_hover = t.text_3;
        theme.colors.slider_bar = t.accent;
        theme.colors.slider_thumb = t.accent;
        theme.font_size = px(14.);
    });
}

struct Tip(SharedString, Theme);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = &self.1;
        div()
            .max_w(px(480.))
            .px_2()
            .py(px(5.))
            .rounded(px(4.))
            .bg(t.flyout)
            .border_1()
            .border_color(t.stroke_strong)
            .shadow_md()
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(t.text)
            .child(self.0.clone())
    }
}

pub fn tip(text: impl Into<SharedString>, t: Theme) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone(), t)).into()
}

/// The coloured square of a category, with its icon or the file type's letters.
pub fn tile(category: Option<&odm_core::Category>, side: f32) -> Div {
    let color = parse(category.map_or("", |c| c.color.as_str()));
    let name = category.map_or("document", |c| c.icon.as_str());
    let badge = category
        .and_then(|c| c.badge.clone())
        .filter(|b| !b.is_empty());
    row()
        .relative()
        .flex_none()
        .justify_center()
        .size(px(side))
        .rounded(px(side * 0.22))
        .bg(color.opacity(0.14))
        .map(|d| match badge {
            Some(b) => d
                .text_color(color)
                .font_weight(FontWeight::BOLD)
                .text_size(px(if b.len() > 3 { 9. } else { 11. }))
                .child(b),
            None => d.child(icon(name, side * 0.56, color)),
        })
}

pub fn bar(t: &Theme, fraction: f64, color: Hsla) -> Div {
    div()
        .relative()
        .h(px(3.))
        .w_full()
        .rounded(px(3.))
        .bg(t.track)
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .rounded(px(3.))
                .bg(color)
                .w(relative(fraction as f32)),
        )
}

/// Busy, but nobody knows how long it takes.
pub fn busy_bar(t: &Theme, id: &str) -> impl IntoElement {
    let light = div()
        .absolute()
        .top_0()
        .h_full()
        .w(relative(0.3))
        .rounded(px(3.))
        .bg(t.accent);
    bar(t, 0.0, t.accent).child(light.with_animation(
        SharedString::from(format!("busy-{id}")),
        Animation::new(Duration::from_millis(1400)).repeat(),
        |d, at| d.left(relative(at * 1.3 - 0.3)),
    ))
}

pub fn button(id: impl Into<SharedString>, t: &Theme, accent: bool) -> Stateful<Div> {
    let id: SharedString = id.into();
    let (bg, hover) = if accent {
        (t.accent, mix(t.accent, t.bg, 0.1))
    } else {
        (t.control, t.control_hover)
    };
    row()
        .id(id)
        .flex_none()
        .justify_center()
        .gap_2()
        .h(px(32.))
        .px_3()
        .rounded(px(4.))
        .border_1()
        .border_color(if accent {
            hsla(0., 0., 0., 0.12)
        } else {
            t.control_stroke
        })
        .bg(bg)
        .text_color(if accent { t.on_accent } else { t.text })
        .hover(move |s| s.bg(hover))
        .active(|s| s.opacity(0.8))
}

/// Minimize, maximize and close, as Windows 11 draws them.
pub fn caption(
    name: &'static str,
    area: WindowControlArea,
    mark: &'static str,
    t: &Theme,
    window: &Window,
) -> impl IntoElement + use<> {
    let (t, close) = (*t, name == "close");
    row()
        .id(name)
        .group(name)
        .flex_none()
        .justify_center()
        .w(px(46.))
        .h_full()
        .window_control_area(area)
        .occlude()
        .hover(move |s| s.bg(if close { parse("c42b1c") } else { t.hover }))
        .active(move |s| {
            s.bg(if close {
                parse("c42b1c").opacity(0.9)
            } else {
                t.press
            })
        })
        .child(
            svg()
                .path(format!("caption/{mark}"))
                .size(px(10.))
                .text_color(if window.is_window_active() {
                    t.text
                } else {
                    t.text_3
                })
                .when(close, |s| {
                    s.group_hover(name, |s| s.text_color(hsla(0., 0., 1., 1.)))
                }),
        )
}

/// The download map: which parts of the file are there.
pub fn segments(v: &View, t: &Theme) -> Div {
    let done = v.status == Status::Completed;
    let map = div()
        .relative()
        .flex_none()
        .h(px(18.))
        .rounded(px(4.))
        .bg(t.track)
        .overflow_hidden();
    let part = |from: f64, to: f64, live: bool| {
        div()
            .absolute()
            .top_0()
            .h_full()
            .left(relative(from as f32))
            .w(relative((to - from).max(0.0) as f32))
            .bg(if live {
                t.accent
            } else {
                t.accent.opacity(0.8)
            })
    };
    if v.segments.is_empty() || done {
        let to = if done { 1.0 } else { percent(v) / 100.0 };
        return map.child(part(0.0, to, false));
    }
    map.children(
        v.segments
            .iter()
            .map(|[start, at, _, live]| part(*start, *at, *live > 0.0)),
    )
}

// ---------- menus ----------
type Act<V> = Rc<dyn Fn(&mut V, &mut Window, &mut Context<V>)>;

/// A line of a menu, or a rule between two groups of lines.
pub enum Line<V> {
    Rule,
    Item {
        mark: &'static str,
        label: SharedString,
        act: Act<V>,
    },
}

impl<V> Line<V> {
    pub fn new(
        mark: &'static str,
        label: impl Into<SharedString>,
        act: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        Self::Item {
            mark,
            label: label.into(),
            act: Rc::new(act),
        }
    }
}

pub enum Place {
    At(Point<Pixels>),
    /// under the drop-down field with this name
    Under(&'static str),
}

pub struct Menu<V> {
    pub place: Place,
    pub lines: Vec<Line<V>>,
}

/// A window that can show a menu.
pub trait HasMenu: Sized + 'static {
    fn theme(&self) -> Theme;
    fn menu(&self) -> Option<&Menu<Self>>;
    fn set_menu(&mut self, menu: Option<Menu<Self>>);
}

fn draw_menu<V: HasMenu>(menu: &Menu<V>, t: Theme, cx: &mut Context<V>) -> AnyElement {
    let lines = menu.lines.iter().enumerate().map(|(i, line)| match line {
        Line::Rule => div()
            .h(px(1.))
            .my_1()
            .flex_none()
            .bg(t.stroke_strong)
            .into_any_element(),
        Line::Item { mark, label, act } => {
            let color = if *mark == "delete" {
                t.critical
            } else {
                t.text
            };
            let act = act.clone();
            row()
                .id(("line", i))
                .flex_none()
                .gap_3()
                .h(px(32.))
                .px_3()
                .rounded(px(4.))
                .text_size(px(13.))
                .text_color(color)
                .hover(|s| s.bg(t.hover))
                .child(if mark.is_empty() {
                    div().size(px(16.)).into_any_element()
                } else {
                    icon(mark, 16., color).into_any_element()
                })
                .child(label.clone())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.set_menu(None);
                    act(this, window, cx);
                    cx.notify();
                }))
                .into_any_element()
        }
    });
    let list = column()
        .id("menu")
        .occlude()
        .min_w(px(180.))
        .max_h(px(420.))
        .overflow_y_scroll()
        .p_1()
        .rounded(px(8.))
        .bg(t.flyout)
        .border_1()
        .border_color(t.stroke_strong)
        .shadow_lg()
        .children(lines)
        .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
            this.set_menu(None);
            cx.notify();
        }));
    let place = match menu.place {
        Place::At(at) => anchored().position(at),
        Place::Under(_) => anchored(),
    };
    deferred(place.snap_to_window_with_margin(px(8.)).child(list))
        .with_priority(3)
        .into_any_element()
}

/// The menu that was opened at some place of the window, not under a field.
pub fn open_menu<V: HasMenu>(this: &V, cx: &mut Context<V>) -> Option<AnyElement> {
    let menu = this.menu()?;
    matches!(menu.place, Place::At(_)).then(|| draw_menu(menu, this.theme(), cx))
}

/// A field with a fixed set of answers.
pub fn select<V: HasMenu>(
    this: &V,
    id: &'static str,
    label: impl Into<SharedString>,
    lines: impl Fn(&V) -> Vec<Line<V>> + 'static,
    cx: &mut Context<V>,
) -> Stateful<Div> {
    let t = this.theme();
    let open = this
        .menu()
        .filter(|m| matches!(m.place, Place::Under(at) if at == id))
        .map(|m| draw_menu(m, t, cx));
    button(id, &t, false)
        .relative()
        .justify_between()
        .child(div().min_w_0().truncate().child(label.into()))
        .child(icon("chevron_down", 12., t.text_2))
        .on_click(cx.listener(move |this, _, _, cx| {
            let menu = Menu {
                place: Place::Under(id),
                lines: lines(this),
            };
            this.set_menu(Some(menu));
            cx.notify();
        }))
        .children(open.map(|m| div().absolute().left_0().top(px(34.)).child(m)))
}

/// The lines of a `select`: what is chosen now has a check mark.
pub fn choices<V, T: PartialEq + Clone + 'static>(
    all: impl IntoIterator<Item = (T, SharedString)>,
    now: &T,
    act: impl Fn(&mut V, T, &mut Window, &mut Context<V>) + 'static,
) -> Vec<Line<V>> {
    let act = Rc::new(act);
    all.into_iter()
        .map(|(value, label)| {
            let mark = if value == *now { "checkmark" } else { "" };
            let act = act.clone();
            Line::new(mark, label, move |this, window, cx| {
                act(this, value.clone(), window, cx)
            })
        })
        .collect()
}

// ---------- fields ----------
/// A text field with the line of Windows 11 under it.
pub fn field(state: &Entity<InputState>, t: &Theme, window: &Window, cx: &App) -> Div {
    let on = gpui_kit::Focusable::focus_handle(state.read(cx), cx).is_focused(window);
    row()
        .relative()
        .h(px(32.))
        .rounded(px(4.))
        .border_1()
        .border_color(t.control_stroke)
        .bg(if on { t.card_solid } else { t.control })
        .child(Input::new(state).appearance(false))
        .child(
            div()
                .absolute()
                .bottom_0()
                .left(px(2.))
                .right(px(2.))
                .h(px(if on { 2. } else { 1. }))
                .bg(if on { t.accent } else { t.control_bottom }),
        )
}

/// A name above whatever answers it.
pub fn labelled(label: impl Into<SharedString>, answer: impl IntoElement) -> Div {
    column()
        .gap(px(6.))
        .child(div().text_size(px(13.)).child(label.into()))
        .child(answer)
}

pub fn switch(t: &Theme, on: bool) -> Div {
    let knob = if on { t.on_accent } else { t.text_2 };
    div()
        .relative()
        .flex_none()
        .w(px(40.))
        .h(px(20.))
        .rounded_full()
        .border_1()
        .border_color(if on { t.accent } else { t.text_2 })
        .when(on, |d| d.bg(t.accent))
        .child(
            div()
                .absolute()
                .top(px(3.))
                .left(px(if on { 23. } else { 3. }))
                .size(px(12.))
                .rounded_full()
                .bg(knob),
        )
}

pub fn check(t: &Theme, on: bool) -> Div {
    row()
        .flex_none()
        .justify_center()
        .size(px(20.))
        .rounded(px(4.))
        .border_1()
        .border_color(if on { t.accent } else { t.text_2 })
        .bg(if on { t.accent } else { t.control })
        .when(on, |d| d.child(icon("checkmark", 14., t.on_accent)))
}

/// A small square button with a picture only.
pub fn icon_button(id: impl Into<SharedString>, mark: &str, t: &Theme) -> Stateful<Div> {
    let id: SharedString = id.into();
    let hover = t.hover;
    row()
        .id(id)
        .flex_none()
        .justify_center()
        .size(px(30.))
        .rounded(px(4.))
        .hover(move |s| s.bg(hover))
        .child(icon(mark, 16., t.text_2))
}

pub fn chip(text: impl Into<SharedString>, t: &Theme, strong: bool) -> Div {
    row()
        .flex_none()
        .px(px(6.))
        .h(px(16.))
        .rounded(px(8.))
        .text_size(px(11.))
        .bg(if strong {
            t.accent.opacity(0.14)
        } else {
            t.hover
        })
        .text_color(if strong { t.accent } else { t.text_2 })
        .child(text.into())
}

/// A line of information with a picture before it.
pub fn info_bar(mark: &str, warn: bool, t: &Theme) -> Div {
    let color = if warn { t.caution } else { t.accent };
    row()
        .items_start()
        .gap_3()
        .px(px(14.))
        .py_3()
        .rounded(px(6.))
        .border_1()
        .border_color(t.stroke)
        .bg(color.opacity(0.1))
        .text_size(px(13.))
        .child(div().mt(px(2.)).child(icon(mark, 16., color)))
}

/// The frame around one setting or one thing in a list.
pub fn panel(t: &Theme) -> Div {
    row()
        .flex_none()
        .gap(px(14.))
        .px_4()
        .py(px(12.))
        .mb_1()
        .rounded(px(6.))
        .border_1()
        .border_color(t.stroke)
        .bg(t.card)
}

/// A name and a smaller explanation under it.
pub fn two_lines(title: impl Into<SharedString>, below: impl Into<SharedString>, t: &Theme) -> Div {
    column()
        .flex_1()
        .min_w_0()
        .child(div().child(title.into()))
        .child(
            div()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(t.text_2)
                .child(below.into()),
        )
}
