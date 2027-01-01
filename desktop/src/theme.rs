use rune::Color;

pub(crate) struct Palette {
    pub background: Color,
    pub layer: Color,
    pub button: Color,
    pub border: Color,
    pub text: Color,
    pub muted: Color,
    pub danger: Color,
    pub focus: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub hover: Color,
    pub pressed: Color,
    pub contrast_hover: Color,
    pub contrast_pressed: Color,
}

// OpenCode desktop's bundled theme, with palette aliases resolved.
pub(crate) fn opencode(dark: bool) -> Palette {
    let (background, layer, button, border, text, muted, focus) = if dark {
        (
            0x161616, 0x242424, 0xffffff0f, 0xffffff1a, 0xfafafa, 0xaeaeae, 0xa2bcff,
        )
    } else {
        (
            0xffffff, 0xfafafa, 0xffffffff, 0x0000001a, 0x161616, 0x5c5c5c, 0x7698fd,
        )
    };
    Palette {
        background: Color::srgb(background),
        layer: Color::srgb(layer),
        button: Color::srgba(button),
        border: Color::srgba(border),
        text: Color::srgb(text),
        muted: Color::srgb(muted),
        danger: Color::srgb(if dark { 0xffa3a3 } else { 0xa12626 }),
        focus: Color::srgb(focus),
        accent: Color::srgb(0x3b5cf6),
        on_accent: Color::srgb(0xffffff),
        hover: Color::srgba(if dark { 0xffffff0f } else { 0x0000000a }),
        pressed: Color::srgba(if dark { 0xffffff1a } else { 0x00000014 }),
        contrast_hover: Color::srgba(if dark { 0x0000003d } else { 0xffffff1f }),
        contrast_pressed: Color::srgba(if dark { 0x00000066 } else { 0xffffff3d }),
    }
}
