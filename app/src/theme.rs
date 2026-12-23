//! The Windows 11 colours of ODM, light and dark.
use gpui_kit::{Hsla, Rgba, hsla, rgb};

#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    pub accent: Hsla,
    pub on_accent: Hsla,
    pub bg: Hsla,
    pub layer: Hsla,
    pub layer_alt: Hsla,
    pub card: Hsla,
    pub card_solid: Hsla,
    pub card_hover: Hsla,
    pub hover: Hsla,
    pub press: Hsla,
    pub stroke: Hsla,
    pub stroke_strong: Hsla,
    pub control: Hsla,
    pub control_hover: Hsla,
    pub control_stroke: Hsla,
    pub control_bottom: Hsla,
    pub text: Hsla,
    pub text_2: Hsla,
    pub text_3: Hsla,
    pub smoke: Hsla,
    pub flyout: Hsla,
    pub success: Hsla,
    pub caution: Hsla,
    pub critical: Hsla,
    pub track: Hsla,
}

fn hex(c: u32) -> Hsla {
    rgb(c).into()
}

/// "#rrggbb"
pub fn parse(c: &str) -> Hsla {
    hex(
        u32::from_str_radix(c.trim_start_matches('#').get(..6).unwrap_or("8a8886"), 16)
            .unwrap_or(0x8a8886),
    )
}

/// `t` = how much of `b`
pub fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (a, b) = (Rgba::from(a), Rgba::from(b));
    let m = |x: f32, y: f32| x * (1.0 - t) + y * t;
    Rgba {
        r: m(a.r, b.r),
        g: m(a.g, b.g),
        b: m(a.b, b.b),
        a: m(a.a, b.a),
    }
    .into()
}

impl Theme {
    /// `accent`: rrggbb from Windows, or empty.
    pub fn new(dark: bool, accent: &str) -> Self {
        let black = |a| hsla(0., 0., 0., a);
        let white = |a| hsla(0., 0., 1., a);
        let own = (accent.len() >= 6).then(|| parse(accent));
        if dark {
            Self {
                dark,
                accent: own.map_or(hex(0x60cdff), |c| mix(c, white(1.), 0.45)),
                on_accent: black(1.),
                bg: hex(0x202020),
                layer: hsla(0., 0., 0.227, 0.3),
                layer_alt: white(0.054),
                card: white(0.0512),
                card_solid: hex(0x2b2b2b),
                card_hover: white(0.0837),
                hover: white(0.0605),
                press: white(0.0419),
                stroke: white(0.0698),
                stroke_strong: white(0.093),
                control: white(0.0605),
                control_hover: white(0.0837),
                control_stroke: white(0.0698),
                control_bottom: white(0.0465),
                text: white(1.),
                text_2: white(0.786),
                text_3: white(0.544),
                smoke: black(0.5),
                flyout: hex(0x2c2c2c),
                success: hex(0x6ccb5f),
                caution: hex(0xfce100),
                critical: hex(0xff99a4),
                track: white(0.12),
            }
        } else {
            Self {
                dark,
                accent: own.map_or(hex(0x005fb8), |c| mix(c, black(1.), 0.12)),
                on_accent: white(1.),
                bg: hex(0xf3f3f3),
                layer: white(0.5),
                layer_alt: white(0.7),
                card: white(0.72),
                card_solid: white(1.),
                card_hover: hsla(0., 0., 0.976, 0.6),
                hover: black(0.037),
                press: black(0.024),
                stroke: black(0.0578),
                stroke_strong: black(0.1),
                control: white(0.7),
                control_hover: hsla(0., 0., 0.976, 0.5),
                control_stroke: black(0.0578),
                control_bottom: black(0.1622),
                text: black(0.896),
                text_2: black(0.606),
                text_3: black(0.446),
                smoke: black(0.3),
                flyout: hex(0xfcfcfc),
                success: hex(0x0f7b0f),
                caution: hex(0x9d5d00),
                critical: hex(0xc42b1c),
                track: black(0.1),
            }
        }
    }
}
