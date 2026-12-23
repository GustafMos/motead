//! The CSS properties: one table row each, plus shorthands. To add a property, add a row (and
//! use it in `layout.rs` or `paint.rs`); parsing, inheritance, transitions and inspection follow.

use crate::value::*;
use mote_core::registry::suggest;
use std::rc::Rc;

pub enum Syn {
    Kw(&'static [&'static str]),
    /// Length, or one of the keywords. The flag allows negative values.
    Len(bool, &'static [&'static str]),
    /// Number in a range, or one of the keywords.
    Num(f32, f32, &'static [&'static str]),
    Color,
    /// Comma separated times.
    Times,
    Custom(&'static str, fn(&[Tok]) -> Result<Val, String>),
}

pub struct Prop {
    pub name: &'static str,
    pub inherited: bool,
    pub initial: &'static str,
    pub syn: Syn,
}

macro_rules! props {
    ($($id:ident $name:literal $inh:literal $init:literal $syn:expr;)*) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        #[repr(u16)]
        enum Ids { $($id),* }
        $(pub const $id: usize = Ids::$id as usize;)*
        pub static PROPS: &[Prop] = &[$(Prop { name: $name, inherited: $inh != 0, initial: $init, syn: $syn }),*];
    };
}

const AUTO_KW: &[&str] = &["auto"];
const NONE_KW: &[&str] = &["none", "auto"];
const NO: &[&str] = &[];
const LINE: &[&str] = &["none", "solid", "dashed", "dotted"];
const ALIGN: &[&str] = &["normal", "stretch", "flex-start", "start", "center", "flex-end", "end", "baseline", "auto"];
const JUSTIFY: &[&str] = &["normal", "flex-start", "start", "center", "flex-end", "end", "space-between", "space-around", "space-evenly", "stretch"];
const INF: f32 = f32::MAX;

props! {
    DISPLAY "display" 0 "inline" Syn::Kw(&["block", "inline", "inline-block", "flex", "inline-flex", "grid", "inline-grid", "none"]);
    POSITION "position" 0 "static" Syn::Kw(&["static", "relative", "absolute", "fixed", "sticky"]);
    TOP "top" 0 "auto" Syn::Len(true, AUTO_KW);
    RIGHT "right" 0 "auto" Syn::Len(true, AUTO_KW);
    BOTTOM "bottom" 0 "auto" Syn::Len(true, AUTO_KW);
    LEFT "left" 0 "auto" Syn::Len(true, AUTO_KW);
    Z_INDEX "z-index" 0 "auto" Syn::Num(-INF, INF, AUTO_KW);
    WIDTH "width" 0 "auto" Syn::Len(false, AUTO_KW);
    HEIGHT "height" 0 "auto" Syn::Len(false, AUTO_KW);
    MIN_WIDTH "min-width" 0 "auto" Syn::Len(false, AUTO_KW);
    MIN_HEIGHT "min-height" 0 "auto" Syn::Len(false, AUTO_KW);
    MAX_WIDTH "max-width" 0 "none" Syn::Len(false, NONE_KW);
    MAX_HEIGHT "max-height" 0 "none" Syn::Len(false, NONE_KW);
    ASPECT_RATIO "aspect-ratio" 0 "auto" Syn::Custom("a ratio such as 16 / 9 or 1", ratio);
    BOX_SIZING "box-sizing" 0 "border-box" Syn::Kw(&["border-box", "content-box"]);
    MARGIN_TOP "margin-top" 0 "0" Syn::Len(true, AUTO_KW);
    MARGIN_RIGHT "margin-right" 0 "0" Syn::Len(true, AUTO_KW);
    MARGIN_BOTTOM "margin-bottom" 0 "0" Syn::Len(true, AUTO_KW);
    MARGIN_LEFT "margin-left" 0 "0" Syn::Len(true, AUTO_KW);
    PADDING_TOP "padding-top" 0 "0" Syn::Len(false, NO);
    PADDING_RIGHT "padding-right" 0 "0" Syn::Len(false, NO);
    PADDING_BOTTOM "padding-bottom" 0 "0" Syn::Len(false, NO);
    PADDING_LEFT "padding-left" 0 "0" Syn::Len(false, NO);
    BORDER_TOP_WIDTH "border-top-width" 0 "3px" Syn::Len(false, NO);
    BORDER_RIGHT_WIDTH "border-right-width" 0 "3px" Syn::Len(false, NO);
    BORDER_BOTTOM_WIDTH "border-bottom-width" 0 "3px" Syn::Len(false, NO);
    BORDER_LEFT_WIDTH "border-left-width" 0 "3px" Syn::Len(false, NO);
    BORDER_TOP_STYLE "border-top-style" 0 "none" Syn::Kw(LINE);
    BORDER_RIGHT_STYLE "border-right-style" 0 "none" Syn::Kw(LINE);
    BORDER_BOTTOM_STYLE "border-bottom-style" 0 "none" Syn::Kw(LINE);
    BORDER_LEFT_STYLE "border-left-style" 0 "none" Syn::Kw(LINE);
    BORDER_TOP_COLOR "border-top-color" 0 "currentcolor" Syn::Color;
    BORDER_RIGHT_COLOR "border-right-color" 0 "currentcolor" Syn::Color;
    BORDER_BOTTOM_COLOR "border-bottom-color" 0 "currentcolor" Syn::Color;
    BORDER_LEFT_COLOR "border-left-color" 0 "currentcolor" Syn::Color;
    RADIUS_TL "border-top-left-radius" 0 "0" Syn::Len(false, NO);
    RADIUS_TR "border-top-right-radius" 0 "0" Syn::Len(false, NO);
    RADIUS_BR "border-bottom-right-radius" 0 "0" Syn::Len(false, NO);
    RADIUS_BL "border-bottom-left-radius" 0 "0" Syn::Len(false, NO);
    FLEX_DIRECTION "flex-direction" 0 "row" Syn::Kw(&["row", "column", "row-reverse", "column-reverse"]);
    FLEX_WRAP "flex-wrap" 0 "nowrap" Syn::Kw(&["nowrap", "wrap", "wrap-reverse"]);
    FLEX_GROW "flex-grow" 0 "0" Syn::Num(0.0, INF, NO);
    FLEX_SHRINK "flex-shrink" 0 "1" Syn::Num(0.0, INF, NO);
    FLEX_BASIS "flex-basis" 0 "auto" Syn::Len(false, AUTO_KW);
    ORDER "order" 0 "0" Syn::Num(-INF, INF, NO);
    ALIGN_ITEMS "align-items" 0 "normal" Syn::Kw(ALIGN);
    ALIGN_SELF "align-self" 0 "auto" Syn::Kw(ALIGN);
    ALIGN_CONTENT "align-content" 0 "normal" Syn::Kw(JUSTIFY);
    JUSTIFY_CONTENT "justify-content" 0 "normal" Syn::Kw(JUSTIFY);
    JUSTIFY_ITEMS "justify-items" 0 "normal" Syn::Kw(ALIGN);
    JUSTIFY_SELF "justify-self" 0 "auto" Syn::Kw(ALIGN);
    ROW_GAP "row-gap" 0 "0" Syn::Len(false, NO);
    COLUMN_GAP "column-gap" 0 "0" Syn::Len(false, NO);
    GRID_COLUMNS "grid-template-columns" 0 "none" Syn::Custom("track sizes such as 100px 1fr auto or repeat(4, 1fr)", tracks);
    GRID_ROWS "grid-template-rows" 0 "none" Syn::Custom("track sizes such as 100px 1fr auto or repeat(4, 1fr)", tracks);
    GRID_AREAS "grid-template-areas" 0 "none" Syn::Custom("one string per row such as \"head head\" \"nav main\"", areas);
    GRID_AUTO_COLUMNS "grid-auto-columns" 0 "auto" Syn::Custom("track sizes", tracks);
    GRID_AUTO_ROWS "grid-auto-rows" 0 "auto" Syn::Custom("track sizes", tracks);
    GRID_AUTO_FLOW "grid-auto-flow" 0 "row" Syn::Custom("row, column, row dense or column dense", grid_flow);
    GRID_COLUMN_START "grid-column-start" 0 "auto" Syn::Custom("a line number, span 2, or an area name", grid_line);
    GRID_COLUMN_END "grid-column-end" 0 "auto" Syn::Custom("a line number, span 2, or an area name", grid_line);
    GRID_ROW_START "grid-row-start" 0 "auto" Syn::Custom("a line number, span 2, or an area name", grid_line);
    GRID_ROW_END "grid-row-end" 0 "auto" Syn::Custom("a line number, span 2, or an area name", grid_line);
    OVERFLOW_X "overflow-x" 0 "visible" Syn::Kw(&["visible", "hidden", "scroll", "auto"]);
    OVERFLOW_Y "overflow-y" 0 "visible" Syn::Kw(&["visible", "hidden", "scroll", "auto"]);
    SCROLLBAR_WIDTH "scrollbar-width" 0 "auto" Syn::Kw(&["auto", "thin", "none"]);
    SCROLLBAR_COLOR "scrollbar-color" 1 "auto" Syn::Custom("two colors: thumb and track", scrollbar);
    BACKGROUND_COLOR "background-color" 0 "transparent" Syn::Color;
    BACKGROUND_IMAGE "background-image" 0 "none" Syn::Custom("url(\"art/x.png\"), linear-gradient(...) radial-gradient(...) or conic-gradient(...)", images);
    BACKGROUND_SIZE "background-size" 0 "auto" Syn::Custom("cover, contain, or a width and height", bg_sizes);
    BACKGROUND_POSITION "background-position" 0 "0% 0%" Syn::Custom("a position such as center, right top or 10px 50%", bg_positions);
    BACKGROUND_REPEAT "background-repeat" 0 "repeat" Syn::Custom("repeat, no-repeat, repeat-x or repeat-y", bg_repeats);
    BORDER_IMAGE_SOURCE "border-image-source" 0 "none" Syn::Custom("url(\"art/frame.png\")", images);
    BORDER_IMAGE_SLICE "border-image-slice" 0 "100%" Syn::Custom("1 to 4 numbers in image pixels, and `fill` to draw the middle", slice);
    BORDER_IMAGE_WIDTH "border-image-width" 0 "auto" Syn::Custom("1 to 4 lengths", four_lens);
    BOX_SHADOW "box-shadow" 0 "none" Syn::Custom("x y blur spread color", box_shadow);
    OPACITY "opacity" 0 "1" Syn::Num(0.0, 1.0, NO);
    TRANSFORM "transform" 0 "none" Syn::Custom("translate(), scale(), rotate(), skew(), rotateX(), rotateY() and perspective()", transform);
    TRANSFORM_ORIGIN "transform-origin" 0 "50% 50%" Syn::Custom("a position such as center, top left or 50% 100%", position);
    BACKDROP_FILTER "backdrop-filter" 0 "none" Syn::Custom("none or blur(8px)", backdrop);
    OUTLINE_WIDTH "outline-width" 0 "3px" Syn::Len(false, NO);
    OUTLINE_STYLE "outline-style" 0 "none" Syn::Kw(LINE);
    OUTLINE_COLOR "outline-color" 0 "currentcolor" Syn::Color;
    OUTLINE_OFFSET "outline-offset" 0 "0" Syn::Len(true, NO);
    COLOR "color" 1 "#ffffff" Syn::Color;
    FONT_FAMILY "font-family" 1 "sans-serif" Syn::Custom("family names or font files, separated by commas", family);
    FONT_SIZE "font-size" 1 "16px" Syn::Len(false, NO);
    FONT_WEIGHT "font-weight" 1 "400" Syn::Custom("normal, bold or 100 to 900", weight);
    FONT_STYLE "font-style" 1 "normal" Syn::Kw(&["normal", "italic", "oblique"]);
    FONT_VARIANT_NUMERIC "font-variant-numeric" 1 "normal" Syn::Kw(&["normal", "tabular-nums"]);
    LINE_HEIGHT "line-height" 1 "normal" Syn::Custom("a multiple such as 1.4, or a length", line_height);
    LETTER_SPACING "letter-spacing" 1 "0" Syn::Len(true, &["normal"]);
    TEXT_ALIGN "text-align" 1 "left" Syn::Kw(&["left", "start", "center", "right", "end", "justify"]);
    TEXT_TRANSFORM "text-transform" 1 "none" Syn::Kw(&["none", "uppercase", "lowercase", "capitalize"]);
    TEXT_DECORATION "text-decoration-line" 1 "none" Syn::Kw(&["none", "underline", "line-through"]);
    WHITE_SPACE "white-space" 1 "normal" Syn::Kw(&["normal", "nowrap", "pre", "pre-wrap", "pre-line"]);
    TEXT_OVERFLOW "text-overflow" 0 "clip" Syn::Kw(&["clip", "ellipsis"]);
    TEXT_SHADOW "text-shadow" 1 "none" Syn::Custom("x y blur color", text_shadow);
    STROKE_WIDTH "-webkit-text-stroke-width" 1 "0" Syn::Len(false, NO);
    STROKE_COLOR "-webkit-text-stroke-color" 1 "currentcolor" Syn::Color;
    LIST_STYLE "list-style-type" 1 "none" Syn::Kw(&["none"]);
    VISIBILITY "visibility" 1 "visible" Syn::Kw(&["visible", "hidden"]);
    POINTER_EVENTS "pointer-events" 1 "normal" Syn::Kw(&["normal", "auto", "none"]);
    CURSOR "cursor" 1 "auto" Syn::Kw(&["auto", "default", "pointer", "text", "move", "grab", "grabbing", "crosshair", "not-allowed", "wait", "help", "none", "ew-resize", "ns-resize"]);
    OBJECT_FIT "object-fit" 0 "fill" Syn::Kw(&["fill", "contain", "cover", "none"]);
    IMAGE_RENDERING "image-rendering" 1 "auto" Syn::Kw(&["auto", "pixelated", "crisp-edges"]);
    CONTENT "content" 0 "none" Syn::Custom("text in quotes or none", content);
    TRANSITION_PROPERTY "transition-property" 0 "all" Syn::Custom("property names, all or none", transition_props);
    TRANSITION_DURATION "transition-duration" 0 "0s" Syn::Times;
    TRANSITION_TIMING "transition-timing-function" 0 "ease" Syn::Custom("ease, linear, ease-in-out, cubic-bezier() or steps()", easings);
    TRANSITION_DELAY "transition-delay" 0 "0s" Syn::Times;
    ANIMATION_NAME "animation-name" 0 "none" Syn::Custom("names of @keyframes", names);
    ANIMATION_DURATION "animation-duration" 0 "0s" Syn::Times;
    ANIMATION_TIMING "animation-timing-function" 0 "ease" Syn::Custom("ease, linear, ease-in-out, cubic-bezier() or steps()", easings);
    ANIMATION_DELAY "animation-delay" 0 "0s" Syn::Times;
    ANIMATION_COUNT "animation-iteration-count" 0 "1" Syn::Custom("a number or infinite", counts);
    ANIMATION_DIRECTION "animation-direction" 0 "normal" Syn::Custom("normal, reverse, alternate or alternate-reverse", |t| kw_list(t, &["normal", "reverse", "alternate", "alternate-reverse"]));
    ANIMATION_FILL "animation-fill-mode" 0 "none" Syn::Custom("none, forwards, backwards or both", |t| kw_list(t, &["none", "forwards", "backwards", "both"]));
    ANIMATION_STATE "animation-play-state" 0 "running" Syn::Custom("running or paused", |t| kw_list(t, &["running", "paused"]));
    // Saved games name running transitions by the number of the row: add new rows at the end.
    CLIP_PATH "clip-path" 0 "none" Syn::Custom("circle(50%), ellipse(50% 30%), inset(10px round 8px), polygon(50% 0, 100% 100%, 0 100%) or path(\"M0 0 ...\")", clip_path);
    FILTER "filter" 0 "none" Syn::Custom("blur(4px), brightness(1.2), contrast(), saturate(), grayscale(), sepia(), invert(), hue-rotate(90deg), opacity() or drop-shadow(0 4px 6px #000)", filter);
    MIX_BLEND "mix-blend-mode" 0 "normal" Syn::Kw(&["normal", "multiply", "screen", "plus-lighter", "lighten"]);
    ISOLATION "isolation" 0 "auto" Syn::Kw(&["auto", "isolate"]);
    PERSPECTIVE "perspective" 0 "none" Syn::Len(false, NONE_KW);
    PERSPECTIVE_ORIGIN "perspective-origin" 0 "50% 50%" Syn::Custom("a position such as center, top left or 50% 100%", position);
    LINE_CLAMP "line-clamp" 0 "none" Syn::Num(1.0, 1000.0, NONE_KW);
    VERTICAL_ALIGN "vertical-align" 0 "baseline" Syn::Kw(&["baseline", "sub", "super"]);
    CONTAINER_TYPE "container-type" 0 "normal" Syn::Kw(&["normal", "inline-size", "size"]);
    CONTAINER_NAME "container-name" 0 "none" Syn::Custom("a name", |t| if is_kw(t, "none") { Ok(NONE) } else { ident(one(t)?).map(|i| Val::Str(i.into())).ok_or_else(String::new) });
    NAV_UP "nav-up" 0 "auto" Syn::Custom("auto, none or the id of an element such as #play", nav);
    NAV_RIGHT "nav-right" 0 "auto" Syn::Custom("auto, none or the id of an element such as #play", nav);
    NAV_DOWN "nav-down" 0 "auto" Syn::Custom("auto, none or the id of an element such as #play", nav);
    NAV_LEFT "nav-left" 0 "auto" Syn::Custom("auto, none or the id of an element such as #play", nav);
    FILL "fill" 1 "#000000" Syn::Custom("a color or none", paint);
    FILL_RULE "fill-rule" 1 "nonzero" Syn::Kw(&["nonzero", "evenodd"]);
    STROKE "stroke" 1 "none" Syn::Custom("a color or none", paint);
    LINE_WIDTH "stroke-width" 1 "1px" Syn::Custom("a width in units of the picture, such as 2", |t| svg_len(one(t)?));
    LINE_CAP "stroke-linecap" 1 "butt" Syn::Kw(&["butt", "round", "square"]);
    LINE_DASH "stroke-dasharray" 1 "none" Syn::Custom("lengths of dashes and gaps such as 6 4, or none", dashes);
    LINE_DASH_OFFSET "stroke-dashoffset" 1 "0" Syn::Custom("a length in units of the picture", |t| svg_len(one(t)?));
}

/// Function names that occur in values.
const FUNCS: &[&str] = &[
    "min", "max", "clamp", "fr", "url", "stop", "shadow", "pair", "rotate", "translate", "scale", "linear-gradient", "radial-gradient", "minmax", "repeat", "span",
    "cubic-bezier", "steps", "blur", "name", "slice", "area", "min-content", "max-content", "auto-fill", "auto-fit", "cover", "contain", "no-repeat", "repeat-x", "repeat-y",
    "ease", "linear", "ease-in", "ease-out", "ease-in-out", "infinite", "all", "row dense", "column dense", "currentcolor", "inherit", "initial", "unset", "fill",
    "sum", "mul", "conic-gradient", "repeating-linear-gradient", "repeating-radial-gradient", "repeating-conic-gradient", "closest-side", "closest-corner", "farthest-side", "farthest-corner",
    "circle", "ellipse", "inset", "polygon", "path", "inset-shadow", "drop-shadow", "brightness", "contrast", "saturate", "grayscale", "sepia", "invert", "hue-rotate", "opacity",
    "rotatex", "rotatey", "translatez", "skew", "perspective", "matrix", "nonzero", "evenodd",
];

/// The static copy of a known keyword.
pub fn intern(s: &str) -> &'static str {
    let lists = PROPS.iter().map(|p| match &p.syn {
        Syn::Kw(k) | Syn::Len(_, k) | Syn::Num(_, _, k) => *k,
        _ => NO,
    });
    lists.chain([FUNCS, &["normal", "reverse", "alternate", "alternate-reverse", "none", "forwards", "backwards", "both", "running", "paused"]]).flatten().copied().find(|k| *k == s).unwrap_or("none")
}

pub fn find(name: &str) -> Option<usize> {
    PROPS.iter().position(|p| p.name == name)
}

/// Computed values of properties, by index.
pub fn initial() -> Rc<Vec<Val>> {
    thread_local! {
        static INIT: Rc<Vec<Val>> = Rc::new(PROPS.iter().enumerate().map(|(i, p)| match p.initial {
            "auto" | "none" if !matches!(p.syn, Syn::Kw(_)) => Val::Kw(intern(p.initial)),
            text => tokenize(text).and_then(|t| longhand(i, &t)).unwrap_or_else(|e| panic!("{}: {e}", p.name)),
        }).collect());
    }
    INIT.with(Rc::clone)
}

/// Shorthand names and what they stand for.
pub const SHORTHANDS: &[(&str, &[usize])] = &[
    ("margin", &[MARGIN_TOP, MARGIN_RIGHT, MARGIN_BOTTOM, MARGIN_LEFT]),
    ("padding", &[PADDING_TOP, PADDING_RIGHT, PADDING_BOTTOM, PADDING_LEFT]),
    ("inset", &[TOP, RIGHT, BOTTOM, LEFT]),
    ("border-width", &[BORDER_TOP_WIDTH, BORDER_RIGHT_WIDTH, BORDER_BOTTOM_WIDTH, BORDER_LEFT_WIDTH]),
    ("border-style", &[BORDER_TOP_STYLE, BORDER_RIGHT_STYLE, BORDER_BOTTOM_STYLE, BORDER_LEFT_STYLE]),
    ("border-color", &[BORDER_TOP_COLOR, BORDER_RIGHT_COLOR, BORDER_BOTTOM_COLOR, BORDER_LEFT_COLOR]),
    ("border-radius", &[RADIUS_TL, RADIUS_TR, RADIUS_BR, RADIUS_BL]),
    ("border-top", &[BORDER_TOP_WIDTH, BORDER_TOP_STYLE, BORDER_TOP_COLOR]),
    ("border-right", &[BORDER_RIGHT_WIDTH, BORDER_RIGHT_STYLE, BORDER_RIGHT_COLOR]),
    ("border-bottom", &[BORDER_BOTTOM_WIDTH, BORDER_BOTTOM_STYLE, BORDER_BOTTOM_COLOR]),
    ("border-left", &[BORDER_LEFT_WIDTH, BORDER_LEFT_STYLE, BORDER_LEFT_COLOR]),
    ("border", &[BORDER_TOP_WIDTH, BORDER_TOP_STYLE, BORDER_TOP_COLOR, BORDER_RIGHT_WIDTH, BORDER_RIGHT_STYLE, BORDER_RIGHT_COLOR, BORDER_BOTTOM_WIDTH, BORDER_BOTTOM_STYLE, BORDER_BOTTOM_COLOR, BORDER_LEFT_WIDTH, BORDER_LEFT_STYLE, BORDER_LEFT_COLOR]),
    ("outline", &[OUTLINE_WIDTH, OUTLINE_STYLE, OUTLINE_COLOR]),
    ("-webkit-text-stroke", &[STROKE_WIDTH, STROKE_COLOR]),
    ("gap", &[ROW_GAP, COLUMN_GAP]),
    ("overflow", &[OVERFLOW_X, OVERFLOW_Y]),
    ("place-items", &[ALIGN_ITEMS, JUSTIFY_ITEMS]),
    ("place-self", &[ALIGN_SELF, JUSTIFY_SELF]),
    ("place-content", &[ALIGN_CONTENT, JUSTIFY_CONTENT]),
    ("flex", &[FLEX_GROW, FLEX_SHRINK, FLEX_BASIS]),
    ("flex-flow", &[FLEX_DIRECTION, FLEX_WRAP]),
    ("grid-column", &[GRID_COLUMN_START, GRID_COLUMN_END]),
    ("grid-row", &[GRID_ROW_START, GRID_ROW_END]),
    ("grid-area", &[GRID_ROW_START, GRID_COLUMN_START, GRID_ROW_END, GRID_COLUMN_END]),
    ("background", &[BACKGROUND_COLOR, BACKGROUND_IMAGE, BACKGROUND_SIZE, BACKGROUND_POSITION, BACKGROUND_REPEAT]),
    ("border-image", &[BORDER_IMAGE_SOURCE, BORDER_IMAGE_SLICE, BORDER_IMAGE_WIDTH]),
    ("font", &[FONT_STYLE, FONT_WEIGHT, FONT_SIZE, LINE_HEIGHT, FONT_FAMILY]),
    ("text-decoration", &[TEXT_DECORATION]),
    ("list-style", &[LIST_STYLE]),
    ("container", &[CONTAINER_NAME, CONTAINER_TYPE]),
    ("transition", &[TRANSITION_PROPERTY, TRANSITION_DURATION, TRANSITION_TIMING, TRANSITION_DELAY]),
    ("animation", &[ANIMATION_NAME, ANIMATION_DURATION, ANIMATION_TIMING, ANIMATION_DELAY, ANIMATION_COUNT, ANIMATION_DIRECTION, ANIMATION_FILL, ANIMATION_STATE]),
];

/// What has to be done again after a change, each including the ones before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Work {
    /// Nothing, or drawing, which every frame does anyway.
    #[default]
    Paint,
    /// Places on the screen, from the boxes that are there.
    Move,
    /// What is in front of what.
    Order,
    Layout,
}

pub fn work(p: usize) -> Work {
    match p {
        TRANSFORM | TRANSFORM_ORIGIN | PERSPECTIVE | PERSPECTIVE_ORIGIN => Work::Move,
        Z_INDEX => Work::Order,
        BORDER_TOP_COLOR..=RADIUS_BL | SCROLLBAR_WIDTH..=OPACITY | BACKDROP_FILTER..=COLOR | TEXT_DECORATION | TEXT_SHADOW | STROKE_WIDTH | STROKE_COLOR | VISIBILITY..=IMAGE_RENDERING
        | TRANSITION_PROPERTY..=ISOLATION | CONTAINER_NAME..=LINE_DASH_OFFSET => Work::Paint,
        _ => Work::Layout,
    }
}

/// Longhands set by a property or shorthand name.
pub fn targets(name: &str) -> Option<Vec<usize>> {
    find(name).map(|p| vec![p]).or_else(|| SHORTHANDS.iter().find(|s| s.0 == name).map(|s| s.1.to_vec()))
}

/// Parse one declaration without `var()` into longhand values.
pub fn parse(name: &str, text: &str) -> Result<Vec<(usize, Val)>, String> {
    let name = match name {
        "word-wrap" | "overflow-wrap" | "user-select" | "-webkit-user-select" | "appearance" | "-webkit-appearance" | "box-decoration-break" => return Err(format!("`{name}` has no effect here; remove it")),
        "-webkit-line-clamp" => "line-clamp",
        "-webkit-box-orient" => return Err("`-webkit-box-orient` is not needed; `line-clamp: 2` alone is enough".into()),
        "text-stroke" => "-webkit-text-stroke",
        "-webkit-backdrop-filter" => "backdrop-filter",
        "grid-gap" => "gap",
        n => n,
    };
    let Some(to) = targets(name) else {
        let hint = suggest(name, PROPS.iter().map(|p| p.name).chain(SHORTHANDS.iter().map(|s| s.0))).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
        return Err(format!("unknown property `{name}`.{hint}"));
    };
    let t = tokenize(text).map_err(|e| format!("{name}: {e}"))?;
    if t.is_empty() {
        return Err(format!("{name}: the value is empty"));
    }
    if let [Tok::Ident(k)] = &t[..] {
        let k = k.to_ascii_lowercase();
        if matches!(k.as_str(), "inherit" | "initial" | "unset") {
            return Ok(to.into_iter().map(|p| (p, Val::Kw(intern(&k)))).collect());
        }
    }
    let values = match find(name) {
        Some(p) => longhand(p, &t).map(|v| vec![(p, v)]),
        None => shorthand(name, &to, &t),
    };
    values.map_err(|e| format!("{name}: {e}"))
}

fn keyword(t: &Tok, allowed: &[&'static str]) -> Result<Val, String> {
    if let Tok::Ident(i) = t {
        let i = i.to_ascii_lowercase();
        if let Some(k) = allowed.iter().find(|k| **k == i) {
            return Ok(Val::Kw(k));
        }
    }
    let hint = match t {
        Tok::Ident(i) => suggest(i, allowed.iter().copied()).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default(),
        _ => String::new(),
    };
    Err(format!("expected {}, got `{}`.{hint}", allowed.join(", "), show_tok(t)))
}

fn one(t: &[Tok]) -> Result<&Tok, String> {
    match t {
        [t] => Ok(t),
        _ => Err(format!("expected one value, got `{}`", show_toks(t))),
    }
}

pub fn longhand(p: usize, t: &[Tok]) -> Result<Val, String> {
    match &PROPS[p].syn {
        Syn::Kw(k) => keyword(one(t)?, k),
        Syn::Len(neg, k) => {
            let t = one(t)?;
            if let Tok::Ident(i) = t {
                if !k.is_empty() {
                    return keyword(t, k).map_err(|e| if i == "none" { e } else { format!("{e} Or use {LENGTH}.") });
                }
            }
            match parse_len(t)? {
                Val::Len(l) if !neg && (l.px < 0.0 || l.pct < 0.0 || l.em < 0.0) && l.vw == 0.0 && l.vh == 0.0 && matches!(t, Tok::Dim(..)) => Err("must not be negative".into()),
                v => Ok(v),
            }
        }
        Syn::Num(lo, hi, k) => {
            let t = one(t)?;
            if matches!(t, Tok::Ident(_)) && !k.is_empty() {
                return keyword(t, k);
            }
            Ok(Val::Num(parse_num(t)?.clamp(*lo, *hi)))
        }
        Syn::Color => parse_col(one(t)?),
        Syn::Times => Ok(Val::list(commas(t).into_iter().map(|t| parse_time(one(t)?).map(Val::Num)).collect::<Result<_, _>>()?)),
        Syn::Custom(what, f) => f(t).map_err(|e| if e.is_empty() { format!("expected {what}, got `{}`", show_toks(t)) } else { e }),
    }
}

// ---------------------------------------------------------------- values with their own grammar
// An empty error message means "not what the table row describes".

fn ident(t: &Tok) -> Option<String> {
    match t {
        Tok::Ident(i) => Some(i.to_ascii_lowercase()),
        _ => None,
    }
}
fn is_kw(t: &[Tok], k: &str) -> bool {
    matches!(t, [Tok::Ident(i)] if i.eq_ignore_ascii_case(k))
}

/// Functions that can stand for a length.
fn is_math(f: &str) -> bool {
    matches!(f, "calc" | "min" | "max" | "clamp")
}

fn ratio(t: &[Tok]) -> Result<Val, String> {
    match t {
        t if is_kw(t, "auto") => Ok(AUTO),
        [n] => Ok(Val::Num(parse_num(n).map_err(|_| "")?)),
        [a, Tok::Delim('/'), b] => Ok(Val::Num(parse_num(a)? / parse_num(b)?.max(1e-6))),
        _ => Err("".into()),
    }
}

fn track(t: &Tok) -> Result<Val, String> {
    match t {
        Tok::Dim(n, u) if u == "fr" => Ok(Val::func("fr", vec![Val::Num(*n)])),
        Tok::Ident(i) if matches!(i.as_str(), "auto" | "min-content" | "max-content") => Ok(Val::Kw(intern(i))),
        Tok::Func(f, a) if f == "minmax" => match commas(a)[..] {
            [[lo], [hi]] => Ok(Val::func("minmax", vec![track(lo)?, track(hi)?])),
            _ => Err("minmax() takes two sizes".into()),
        },
        t => parse_len(t).map_err(|_| String::new()),
    }
}

fn tracks(t: &[Tok]) -> Result<Val, String> {
    if is_kw(t, "none") {
        return Ok(NONE);
    }
    Ok(Val::list(t.iter().map(|t| match t {
        Tok::Func(f, a) if f == "repeat" => {
            let parts = commas(a);
            let [[count], sizes] = parts[..] else { return Err("write repeat(4, 1fr) or repeat(auto-fill, 80px)".into()) };
            let count = match count {
                Tok::Ident(i) if i == "auto-fill" || i == "auto-fit" => Val::Kw(intern(i)),
                t => Val::Num(parse_num(t)?.clamp(1.0, 1000.0)),
            };
            let mut v = vec![count];
            for s in sizes {
                v.push(track(s)?);
            }
            Ok(Val::func("repeat", v))
        }
        Tok::Delim('[') | Tok::Delim(']') => Err("named grid lines are not supported; use grid-template-areas".into()),
        t => track(t),
    }).collect::<Result<_, String>>()?))
}

fn areas(t: &[Tok]) -> Result<Val, String> {
    if is_kw(t, "none") {
        return Ok(NONE);
    }
    let rows: Vec<Val> = t.iter().map(|t| match t {
        Tok::Str(s) => Ok(Val::Str(s.as_str().into())),
        _ => Err(String::new()),
    }).collect::<Result<_, _>>()?;
    let n = |v: &Val| v.str().split_whitespace().count();
    if rows.windows(2).any(|w| n(&w[0]) != n(&w[1])) {
        return Err("every row needs the same number of names".into());
    }
    Ok(Val::list(rows))
}

fn grid_flow(t: &[Tok]) -> Result<Val, String> {
    let words: Vec<String> = t.iter().filter_map(ident).collect();
    match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["row"] => Ok(Val::Kw("row")),
        ["column"] => Ok(Val::Kw("column")),
        ["dense"] | ["row", "dense"] => Ok(Val::Kw("row dense")),
        ["column", "dense"] => Ok(Val::Kw("column dense")),
        _ => Err("".into()),
    }
}

fn grid_line(t: &[Tok]) -> Result<Val, String> {
    match t {
        t if is_kw(t, "auto") => Ok(AUTO),
        [Tok::Num(n)] if n.fract() == 0.0 && *n != 0.0 => Ok(Val::Num(*n)),
        [Tok::Ident(s), Tok::Num(n)] if s == "span" && *n >= 1.0 => Ok(Val::func("span", vec![Val::Num(n.floor())])),
        [Tok::Ident(s)] => Ok(Val::Str(s.as_str().into())),
        _ => Err("".into()),
    }
}

fn scrollbar(t: &[Tok]) -> Result<Val, String> {
    match t {
        t if is_kw(t, "auto") => Ok(AUTO),
        [a, b] => Ok(Val::list(vec![parse_col(a)?, parse_col(b)?])),
        _ => Err("".into()),
    }
}

fn image(t: &[Tok]) -> Result<Val, String> {
    match t {
        [Tok::Func(f, a)] if f == "url" => match &a[..] {
            [Tok::Str(s)] => Ok(Val::func("url", vec![Val::Str(s.as_str().into())])),
            _ => Err("write url(\"art/image.png\")".into()),
        },
        [Tok::Func(f, a)] if f.ends_with("gradient") => gradient(f, a),
        _ => Err("".into()),
    }
}

/// Arguments: linear: angle; radial: size, center; conic: start angle, center. Then the stops.
fn gradient(name: &str, a: &[Tok]) -> Result<Val, String> {
    let kind = name.trim_start_matches("repeating-");
    if !matches!(kind, "linear-gradient" | "radial-gradient" | "conic-gradient") {
        return Err(format!("`{name}()` does not exist; there are linear-gradient(), radial-gradient() and conic-gradient(), also with `repeating-` before them"));
    }
    let mut parts = commas(a);
    let mut head = vec![];
    let first = parts.first().copied().unwrap_or(&[]);
    let words = || first.iter().filter_map(ident);
    let mut used = false;
    // The part after `at`.
    let split = first.iter().position(|t| ident(t).as_deref() == Some("at"));
    let center = |t: &[Tok]| position(t).map_err(|_| "after `at` write a position such as center or 30% 70%".to_string());
    let middle = || Val::func("pair", vec![Val::Len(Len { pct: 0.5, ..Default::default() }), Val::Len(Len { pct: 0.5, ..Default::default() })]);
    match kind {
        "radial-gradient" => {
            let (size, at) = split.map_or((first, None), |i| (&first[..i], Some(&first[i + 1..])));
            let sized = !size.is_empty() && size.iter().all(|t| matches!(t, Tok::Dim(..)));
            used = at.is_some() || sized || words().any(|i| matches!(&*i, "circle" | "ellipse" | "closest-side" | "farthest-corner" | "farthest-side" | "closest-corner"));
            let mut round = false;
            let mut lens = vec![];
            let mut extent = "farthest-corner";
            for t in size.iter().filter(|_| used) {
                match ident(t).as_deref() {
                    Some("circle") => round = true,
                    Some("ellipse") => {}
                    Some(k @ ("closest-side" | "farthest-corner" | "farthest-side" | "closest-corner")) => extent = intern(k),
                    Some(k) => return Err(format!("unexpected `{k}` in radial-gradient()")),
                    None => lens.push(parse_len(t)?),
                }
            }
            head.push(match lens.len() {
                0 => Val::func(if round { "circle" } else { "ellipse" }, vec![Val::Kw(extent)]),
                1 => Val::func("circle", lens),
                _ => Val::func("ellipse", lens),
            });
            head.push(at.map_or_else(|| Ok(middle()), center)?);
        }
        "conic-gradient" => {
            let (from, at) = split.map_or((first, None), |i| (&first[..i], Some(&first[i + 1..])));
            let angle = match from {
                [Tok::Ident(f), t] if f == "from" => Some(parse_angle(t)?),
                _ => None,
            };
            used = at.is_some() || angle.is_some();
            head.push(Val::Num(angle.unwrap_or(0.0)));
            head.push(at.map_or_else(|| Ok(middle()), center)?);
        }
        _ => {
            let angle = match first {
                [t @ (Tok::Dim(..) | Tok::Num(_))] => Some(parse_angle(t)?),
                [Tok::Ident(to), ..] if to == "to" => {
                    let has = |s: &str| words().any(|x| x == s);
                    Some(match (has("top"), has("right"), has("bottom"), has("left")) {
                        (true, false, _, false) => 0.0,
                        (true, true, ..) => 45.0,
                        (false, true, false, _) => 90.0,
                        (_, true, true, _) => 135.0,
                        (false, false, true, false) => 180.0,
                        (_, _, true, true) => 225.0,
                        (false, false, false, true) => 270.0,
                        (true, _, _, true) => 315.0,
                        _ => return Err("write a direction such as `to right` or `to bottom left`".into()),
                    })
                }
                _ => None,
            };
            used |= angle.is_some();
            head.push(Val::Num(angle.unwrap_or(180.0)));
        }
    }
    if used {
        parts.remove(0);
    }
    let conic = kind == "conic-gradient";
    let mut stops: Vec<(Val, Option<Val>)> = vec![];
    for p in parts {
        let (c, at) = p.split_first().ok_or("a color is missing in the gradient")?;
        let c = parse_col(c)?;
        if at.is_empty() {
            stops.push((c.clone(), None));
        }
        for t in at {
            let v = match t {
                Tok::Dim(..) if conic && parse_angle(t).is_ok() => Val::Len(Len { pct: parse_angle(t)? / 360.0, ..Default::default() }),
                Tok::Dim(_, u) if conic && u != "%" => return Err(format!("stops of a conic gradient are angles or percentages, got `{}`", show_tok(t))),
                t => parse_len(t)?,
            };
            stops.push((c.clone(), Some(v)));
        }
    }
    if stops.len() < 2 || stops.len() > mote_core::draw::STOPS {
        return Err(format!("a gradient needs 2 to {} color stops, got {}", mote_core::draw::STOPS, stops.len()));
    }
    // Stops without a position are spread evenly between their neighbours.
    let n = stops.len();
    let pct = |pct: f32| Val::Len(Len { pct, ..Default::default() });
    stops[0].1.get_or_insert(pct(0.0));
    stops[n - 1].1.get_or_insert(pct(1.0));
    let mut i = 1;
    while i < n {
        if stops[i].1.is_none() {
            let end = (i..n).find(|k| stops[*k].1.is_some()).unwrap();
            let (a, b) = (stops[i - 1].1.clone().unwrap(), stops[end].1.clone().unwrap());
            for (k, stop) in stops.iter_mut().enumerate().take(end).skip(i) {
                stop.1 = a.lerp(&b, (k + 1 - i) as f32 / (end + 1 - i) as f32);
            }
            i = end;
        }
        i += 1;
    }
    head.extend(stops.into_iter().map(|(c, p)| Val::func("stop", vec![c, p.unwrap()])));
    Ok(Val::func(intern(name), head))
}

fn images(t: &[Tok]) -> Result<Val, String> {
    if is_kw(t, "none") {
        return Ok(NONE);
    }
    Ok(Val::list(commas(t).into_iter().map(image).collect::<Result<_, _>>()?))
}

fn bg_size(t: &[Tok]) -> Result<Val, String> {
    let len = |t: &Tok| if ident(t).as_deref() == Some("auto") { Ok(AUTO) } else { parse_len(t) };
    match t {
        [Tok::Ident(i)] if matches!(i.as_str(), "cover" | "contain") => Ok(Val::Kw(intern(i))),
        [a] => Ok(Val::func("pair", vec![len(a)?, AUTO])),
        [a, b] => Ok(Val::func("pair", vec![len(a)?, len(b)?])),
        _ => Err("".into()),
    }
}
fn bg_sizes(t: &[Tok]) -> Result<Val, String> {
    Ok(Val::list(commas(t).into_iter().map(bg_size).collect::<Result<_, _>>()?))
}

fn position(t: &[Tok]) -> Result<Val, String> {
    let pct = |p: f32| Val::Len(Len { pct: p, ..Default::default() });
    let (mut x, mut y) = (None, None);
    let mut free = vec![];
    for t in t {
        match ident(t).as_deref() {
            Some("left") => x = Some(pct(0.0)),
            Some("right") => x = Some(pct(1.0)),
            Some("top") => y = Some(pct(0.0)),
            Some("bottom") => y = Some(pct(1.0)),
            Some("center") => free.push(pct(0.5)),
            Some(_) => return Err("".into()),
            None => free.push(parse_len(t)?),
        }
    }
    if t.len() > 2 || t.is_empty() {
        return Err("write one or two values, such as `right top` or `50% 10px`".into());
    }
    for f in free {
        if x.is_none() {
            x = Some(f);
        } else if y.is_none() {
            y = Some(f);
        }
    }
    Ok(Val::func("pair", vec![x.unwrap_or(pct(0.5)), y.unwrap_or(pct(0.5))]))
}
fn bg_positions(t: &[Tok]) -> Result<Val, String> {
    Ok(Val::list(commas(t).into_iter().map(position).collect::<Result<_, _>>()?))
}
fn bg_repeats(t: &[Tok]) -> Result<Val, String> {
    kw_list(t, &["repeat", "no-repeat", "repeat-x", "repeat-y"])
}

fn kw_list(t: &[Tok], k: &[&'static str]) -> Result<Val, String> {
    Ok(Val::list(commas(t).into_iter().map(|t| keyword(one(t)?, k)).collect::<Result<_, _>>()?))
}

/// CSS order of one to four values: top, right, bottom, left.
fn four<T: Clone>(v: Vec<T>) -> Result<[T; 4], String> {
    let i = match v.len() {
        1 => [0, 0, 0, 0],
        2 => [0, 1, 0, 1],
        3 => [0, 1, 2, 1],
        4 => [0, 1, 2, 3],
        n => return Err(format!("expected 1 to 4 values, got {n}")),
    };
    Ok(i.map(|i| v[i].clone()))
}

fn slice(t: &[Tok]) -> Result<Val, String> {
    let fill = t.iter().any(|t| ident(t).as_deref() == Some("fill"));
    let n = t.iter().filter(|t| ident(t).as_deref() != Some("fill")).map(|t| match t {
        Tok::Num(n) => Ok(Val::px(*n)),
        Tok::Dim(_, u) if u == "%" => parse_len(t),
        _ => Err(String::new()),
    }).collect::<Result<Vec<_>, _>>()?;
    let [a, b, c, d] = four(n)?;
    Ok(Val::func("slice", vec![a, b, c, d, Val::Num(fill as u8 as f32)]))
}
fn four_lens(t: &[Tok]) -> Result<Val, String> {
    if is_kw(t, "auto") {
        return Ok(AUTO);
    }
    Ok(Val::list(four(t.iter().map(parse_len).collect::<Result<Vec<_>, _>>()?)?.to_vec()))
}

fn shadows(t: &[Tok], lens: usize) -> Result<Val, String> {
    if is_kw(t, "none") {
        return Ok(NONE);
    }
    Ok(Val::list(commas(t).into_iter().map(|t| {
        let (mut v, mut color) = (vec![], Val::Color(mote_core::glam::Vec4::new(0.0, 0.0, 0.0, 1.0)));
        let mut kind = "shadow";
        for t in t {
            match t {
                Tok::Ident(i) if i == "inset" && lens == 4 => kind = "inset-shadow",
                Tok::Num(_) | Tok::Dim(..) => v.push(parse_len(t)?),
                Tok::Func(f, _) if is_math(f) => v.push(parse_len(t)?),
                t => color = parse_col(t)?,
            }
        }
        if v.len() < 2 || v.len() > lens {
            return Err(String::new());
        }
        v.resize(lens, Val::px(0.0));
        v.push(color);
        Ok(Val::func(kind, v))
    }).collect::<Result<_, String>>()?))
}
fn box_shadow(t: &[Tok]) -> Result<Val, String> {
    shadows(t, 4)
}
fn text_shadow(t: &[Tok]) -> Result<Val, String> {
    shadows(t, 3)
}

fn transform(t: &[Tok]) -> Result<Val, String> {
    if is_kw(t, "none") {
        return Ok(NONE);
    }
    Ok(Val::list(t.iter().map(|t| {
        let Tok::Func(f, a) = t else { return Err(String::new()) };
        let parts: Vec<&Tok> = commas(a).into_iter().map(one).collect::<Result<_, _>>()?;
        let f = f.to_ascii_lowercase();
        let angle = |t: &Tok| parse_angle(t).map(Val::Num);
        let zero = || Val::px(0.0);
        Ok(match (f.as_str(), &parts[..]) {
            ("translate", [x]) | ("translatex", [x]) => Val::func("translate", vec![parse_len(x)?, zero()]),
            ("translate", [x, y]) => Val::func("translate", vec![parse_len(x)?, parse_len(y)?]),
            ("translatey", [y]) => Val::func("translate", vec![zero(), parse_len(y)?]),
            ("scale", [s]) => Val::func("scale", vec![Val::Num(parse_num(s)?), Val::Num(parse_num(s)?)]),
            ("scale", [x, y]) => Val::func("scale", vec![Val::Num(parse_num(x)?), Val::Num(parse_num(y)?)]),
            ("scalex", [x]) => Val::func("scale", vec![Val::Num(parse_num(x)?), Val::Num(1.0)]),
            ("scaley", [y]) => Val::func("scale", vec![Val::Num(1.0), Val::Num(parse_num(y)?)]),
            ("rotate" | "rotatez", [r]) => Val::func("rotate", vec![Val::Num(parse_angle(r)?)]),
            ("rotatex", [r]) => Val::func("rotatex", vec![angle(r)?]),
            ("rotatey", [r]) => Val::func("rotatey", vec![angle(r)?]),
            ("translatez", [z]) => Val::func("translatez", vec![parse_len(z)?]),
            ("skew", [x, y]) => Val::func("skew", vec![angle(x)?, angle(y)?]),
            ("skew" | "skewx", [x]) => Val::func("skew", vec![angle(x)?, Val::Num(0.0)]),
            ("skewy", [y]) => Val::func("skew", vec![Val::Num(0.0), angle(y)?]),
            ("perspective", [d]) => Val::func("perspective", vec![parse_len(d)?]),
            ("matrix", [_, _, _, _, _, _]) => Val::func("matrix", parts.iter().map(|p| parse_num(p).map(Val::Num)).collect::<Result<_, _>>()?),
            (f, _) => return Err(format!("{f}() is not supported or has the wrong number of values; there are translate(), scale(), rotate(), skew(), rotateX(), rotateY(), translateZ(), perspective() and matrix()")),
        })
    }).collect::<Result<_, String>>()?))
}

fn filter(t: &[Tok]) -> Result<Val, String> {
    if is_kw(t, "none") {
        return Ok(NONE);
    }
    Ok(Val::list(t.iter().map(|t| {
        let Tok::Func(f, a) = t else { return Err(String::new()) };
        Ok(match f.as_str() {
            "blur" => Val::func("blur", vec![parse_len(one(a)?)?]),
            "hue-rotate" => Val::func("hue-rotate", vec![Val::Num(parse_angle(one(a)?)?)]),
            "drop-shadow" => match shadows(a, 3)?.items() {
                [Val::Func(_, v)] => Val::Func("drop-shadow", v.clone()),
                _ => return Err("drop-shadow() takes x, y, blur and color".into()),
            },
            "brightness" | "contrast" | "saturate" | "grayscale" | "sepia" | "invert" | "opacity" => Val::func(intern(f), vec![Val::Num(if a.is_empty() { 1.0 } else { parse_num(one(a)?)?.max(0.0) })]),
            _ => return Err(String::new()),
        })
    }).collect::<Result<_, String>>()?))
}

fn clip_path(t: &[Tok]) -> Result<Val, String> {
    let Ok(Tok::Func(f, a)) = one(t) else { return if is_kw(t, "none") { Ok(NONE) } else { Err("".into()) } };
    let at = a.iter().position(|t| ident(t).as_deref() == Some("at"));
    let (size, center) = (&a[..at.unwrap_or(a.len())], position(at.map_or(&[Tok::Ident("center".into())][..], |i| &a[i + 1..]))?);
    let radius = |t: &Tok| match ident(t).as_deref() {
        Some(k @ ("closest-side" | "farthest-side")) => Ok(Val::Kw(intern(k))),
        _ => parse_len(t),
    };
    Ok(match (f.as_str(), size) {
        ("circle", []) => Val::func("circle", vec![Val::Kw("closest-side"), center]),
        ("circle", [r]) => Val::func("circle", vec![radius(r)?, center]),
        ("ellipse", []) => Val::func("ellipse", vec![Val::Kw("closest-side"), Val::Kw("closest-side"), center]),
        ("ellipse", [x, y]) => Val::func("ellipse", vec![radius(x)?, radius(y)?, center]),
        ("inset", _) => {
            let round = a.iter().position(|t| ident(t).as_deref() == Some("round"));
            let sides = four(a[..round.unwrap_or(a.len())].iter().map(parse_len).collect::<Result<Vec<_>, _>>()?)?;
            let radii = match round {
                Some(i) => four(a[i + 1..].iter().map(parse_len).collect::<Result<Vec<_>, _>>()?)?,
                None => [0; 4].map(|_| Val::px(0.0)),
            };
            Val::func("inset", sides.into_iter().chain(radii).collect())
        }
        ("polygon", _) => {
            let mut points = commas(a);
            let rule = match points[0] {
                [Tok::Ident(i)] if i == "evenodd" || i == "nonzero" => Val::Kw(intern(i)),
                _ => Val::Kw("nonzero"),
            };
            if matches!(points[0], [Tok::Ident(_)]) {
                points.remove(0);
            }
            let mut v = vec![rule];
            for p in points {
                let [x, y] = p else { return Err(format!("a point of polygon() is two lengths such as `50% 0`, got `{}`", show_toks(p))) };
                v.push(Val::func("pair", vec![parse_len(x)?, parse_len(y)?]));
            }
            if v.len() < 4 {
                return Err("polygon() needs at least three points".into());
            }
            Val::func("polygon", v)
        }
        ("path", [Tok::Str(d)]) => {
            crate::svg::path(d, 0.5)?;
            Val::func("path", vec![Val::Str(d.as_str().into())])
        }
        _ => return Err("".into()),
    })
}

fn nav(t: &[Tok]) -> Result<Val, String> {
    match one(t)? {
        Tok::Hash(id) => Ok(Val::Str(id.as_str().into())),
        t if is_kw(std::slice::from_ref(t), "auto") => Ok(AUTO),
        t if is_kw(std::slice::from_ref(t), "none") => Ok(NONE),
        _ => Err("".into()),
    }
}

fn paint(t: &[Tok]) -> Result<Val, String> {
    match one(t)? {
        t if is_kw(std::slice::from_ref(t), "none") => Ok(NONE),
        Tok::Func(f, _) if f == "url" => Err("url() is not supported here; use a color".into()),
        t => parse_col(t),
    }
}
/// SVG lengths are plain numbers.
fn svg_len(t: &Tok) -> Result<Val, String> {
    match t {
        Tok::Num(n) => Ok(Val::px(*n)),
        t => parse_len(t),
    }
}
fn dashes(t: &[Tok]) -> Result<Val, String> {
    if is_kw(t, "none") {
        return Ok(NONE);
    }
    Ok(Val::list(t.iter().filter(|t| **t != Tok::Delim(',')).map(svg_len).collect::<Result<_, _>>()?))
}

fn backdrop(t: &[Tok]) -> Result<Val, String> {
    match t {
        t if is_kw(t, "none") => Ok(NONE),
        [Tok::Func(f, a)] if f == "blur" => Ok(Val::func("blur", vec![parse_len(one(a)?)?])),
        _ => Err("".into()),
    }
}

fn family(t: &[Tok]) -> Result<Val, String> {
    let v: Vec<String> = commas(t).into_iter().map(|t| match t {
        [Tok::Str(s)] => Ok(s.clone()),
        [Tok::Func(f, a)] if f == "url" => match &a[..] {
            [Tok::Str(s)] => Ok(s.clone()),
            _ => Err(String::new()),
        },
        t if !t.is_empty() && t.iter().all(|t| matches!(t, Tok::Ident(_))) => Ok(show_toks(t)),
        _ => Err(String::new()),
    }).collect::<Result<_, _>>()?;
    Ok(Val::Str(v.join(", ").into()))
}

fn weight(t: &[Tok]) -> Result<Val, String> {
    Ok(Val::Num(match one(t)? {
        Tok::Num(n) if (1.0..=1000.0).contains(n) => *n,
        Tok::Ident(i) if i == "normal" => 400.0,
        Tok::Ident(i) if i == "bold" => 700.0,
        _ => return Err("".into()),
    }))
}

fn line_height(t: &[Tok]) -> Result<Val, String> {
    match one(t)? {
        t if ident(t).as_deref() == Some("normal") => Ok(Val::Num(1.25)),
        Tok::Num(n) if *n >= 0.0 => Ok(Val::Num(*n)),
        t => parse_len(t).map_err(|_| String::new()),
    }
}

fn content(t: &[Tok]) -> Result<Val, String> {
    match t {
        t if is_kw(t, "none") || is_kw(t, "normal") => Ok(NONE),
        [Tok::Str(s)] => Ok(Val::Str(s.as_str().into())),
        _ => Err("".into()),
    }
}

fn transition_props(t: &[Tok]) -> Result<Val, String> {
    if is_kw(t, "none") {
        return Ok(NONE);
    }
    let mut v = vec![];
    for t in commas(t) {
        let n = one(t)?;
        let n = ident(n).ok_or("")?;
        if n == "all" {
            v.push(Val::Kw("all"));
        } else if targets(&n).is_some() {
            v.push(Val::Str(n.into()));
        } else {
            let hint = suggest(&n, PROPS.iter().map(|p| p.name)).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
            return Err(format!("there is no property `{n}` to animate.{hint}"));
        }
    }
    Ok(Val::list(v))
}

fn easing(t: &Tok) -> Result<Val, String> {
    match t {
        Tok::Ident(i) if matches!(i.as_str(), "ease" | "linear" | "ease-in" | "ease-out" | "ease-in-out") => Ok(Val::Kw(intern(i))),
        Tok::Ident(i) if i == "step-end" => Ok(Val::func("steps", vec![Val::Num(1.0)])),
        Tok::Func(f, a) if f == "cubic-bezier" => {
            let v: Vec<Val> = commas(a).into_iter().map(|t| parse_num(one(t)?).map(Val::Num)).collect::<Result<_, _>>()?;
            if v.len() != 4 {
                return Err("cubic-bezier() takes four numbers".into());
            }
            Ok(Val::func("cubic-bezier", v))
        }
        Tok::Func(f, a) if f == "steps" => Ok(Val::func("steps", vec![Val::Num(parse_num(commas(a)[0].first().ok_or("steps() needs a count")?)?.max(1.0).floor())])),
        _ => Err("".into()),
    }
}
fn easings(t: &[Tok]) -> Result<Val, String> {
    Ok(Val::list(commas(t).into_iter().map(|t| easing(one(t)?)).collect::<Result<_, _>>()?))
}
fn names(t: &[Tok]) -> Result<Val, String> {
    Ok(Val::list(commas(t).into_iter().map(|t| match one(t)? {
        Tok::Ident(i) if i == "none" => Ok(NONE),
        Tok::Ident(i) | Tok::Str(i) => Ok(Val::Str(i.as_str().into())),
        _ => Err(String::new()),
    }).collect::<Result<_, _>>()?))
}
fn counts(t: &[Tok]) -> Result<Val, String> {
    Ok(Val::list(commas(t).into_iter().map(|t| match one(t)? {
        Tok::Ident(i) if i == "infinite" => Ok(Val::Kw("infinite")),
        Tok::Num(n) if *n >= 0.0 => Ok(Val::Num(*n)),
        _ => Err(String::new()),
    }).collect::<Result<_, _>>()?))
}

// ---------------------------------------------------------------- shorthands

fn shorthand(name: &str, to: &[usize], t: &[Tok]) -> Result<Vec<(usize, Val)>, String> {
    let init = initial();
    let each = |vals: Vec<Val>| to.iter().copied().zip(vals).collect::<Vec<_>>();
    match name {
        "margin" | "padding" | "inset" | "border-width" | "border-style" | "border-color" | "border-radius" => {
            if t.contains(&Tok::Delim('/')) {
                return Err("elliptic corners (`/`) are not supported".into());
            }
            Ok(each(four(t.iter().map(|t| longhand(to[0], std::slice::from_ref(t))).collect::<Result<Vec<_>, _>>()?)?.to_vec()))
        }
        "border" | "border-top" | "border-right" | "border-bottom" | "border-left" | "outline" | "-webkit-text-stroke" => {
            let stroke = name == "-webkit-text-stroke";
            let mut width = if stroke { Val::px(0.0) } else { init[to[0]].clone() };
            let (mut style, mut color) = (NONE, Val::Kw("currentcolor"));
            for t in t {
                match t {
                    Tok::Ident(i) if LINE.contains(&i.as_str()) => style = Val::Kw(intern(i)),
                    Tok::Ident(i) if matches!(i.as_str(), "double" | "groove" | "ridge" | "inset" | "outset") => return Err(format!("line style `{i}` is not supported; use solid, dashed or dotted")),
                    Tok::Num(_) | Tok::Dim(..) => width = parse_len(t)?,
                    Tok::Func(f, _) if is_math(f) => width = parse_len(t)?,
                    t => color = parse_col(t)?,
                }
            }
            if !stroke && style == NONE && t.len() > 1 {
                return Err("add the line style, for example `1px solid #fff`".into());
            }
            let set = if stroke { vec![width, color] } else { vec![width, style, color] };
            Ok(each(set.iter().cycle().take(to.len()).cloned().collect()))
        }
        "gap" | "overflow" | "place-items" | "place-self" | "place-content" => match t {
            [a] => Ok(vec![(to[0], longhand(to[0], std::slice::from_ref(a))?), (to[1], longhand(to[1], std::slice::from_ref(a))?)]),
            [a, b] => Ok(vec![(to[0], longhand(to[0], std::slice::from_ref(a))?), (to[1], longhand(to[1], std::slice::from_ref(b))?)]),
            _ => Err("expected one or two values".into()),
        },
        "flex" => {
            if is_kw(t, "none") {
                return Ok(each(vec![Val::Num(0.0), Val::Num(0.0), AUTO]));
            }
            if is_kw(t, "auto") {
                return Ok(each(vec![Val::Num(1.0), Val::Num(1.0), AUTO]));
            }
            let (mut nums, mut basis) = (vec![], None);
            for t in t {
                match t {
                    // `1 1 0`: the third number is the basis.
                    Tok::Num(n) if nums.len() < 2 || *n != 0.0 => nums.push(Val::Num(*n)),
                    t => basis = Some(longhand(FLEX_BASIS, std::slice::from_ref(t))?),
                }
            }
            if nums.len() > 2 {
                return Err("write `flex: grow shrink basis`, for example 1 1 0px".into());
            }
            let grow = nums.first().cloned().unwrap_or(Val::Num(1.0));
            let shrink = nums.get(1).cloned().unwrap_or(Val::Num(1.0));
            Ok(each(vec![grow, shrink, basis.unwrap_or(Val::Len(Len::default()))]))
        }
        "flex-flow" => {
            let mut v = vec![init[FLEX_DIRECTION].clone(), init[FLEX_WRAP].clone()];
            for t in t {
                match longhand(FLEX_DIRECTION, std::slice::from_ref(t)) {
                    Ok(d) => v[0] = d,
                    Err(_) => v[1] = longhand(FLEX_WRAP, std::slice::from_ref(t))?,
                }
            }
            Ok(each(v))
        }
        "grid-column" | "grid-row" | "grid-area" => {
            let parts: Vec<Val> = t.split(|t| *t == Tok::Delim('/')).map(|t| grid_line(t).map_err(|_| format!("expected a line number, `span 2` or an area name, got `{}`", show_toks(t)))).collect::<Result<_, _>>()?;
            if parts.len() > to.len() {
                return Err("too many `/` parts".into());
            }
            // A lone area name applies to every side it is not given for.
            Ok(to.iter().enumerate().map(|(i, p)| {
                let v = parts.get(i).cloned().unwrap_or_else(|| {
                    let from = parts.get(i % 2 * (name == "grid-area") as usize).or(parts.first());
                    from.filter(|v| matches!(v, Val::Str(_))).cloned().unwrap_or(AUTO)
                });
                (*p, v)
            }).collect())
        }
        "background" => {
            let mut out = each(to.iter().map(|p| init[*p].clone()).collect());
            let layers = commas(t);
            let (mut image_l, mut size_l, mut pos_l, mut rep_l) = (vec![], vec![], vec![], vec![]);
            for (n, l) in layers.iter().enumerate() {
                let (mut img, mut size, mut pos, mut rep) = (None, None, vec![], vec![]);
                let mut it = l.iter().peekable();
                while let Some(t) = it.next() {
                    match t {
                        Tok::Func(f, _) if f == "url" || f.ends_with("gradient") => img = Some(image(std::slice::from_ref(t))?),
                        Tok::Delim('/') => {
                            let mut s = vec![];
                            while let Some(t) = it.next_if(|t| matches!(t, Tok::Dim(..) | Tok::Num(_)) || matches!(ident(t).as_deref(), Some("cover" | "contain" | "auto")) || matches!(t, Tok::Func(f, _) if is_math(f))) {
                                s.push(t.clone());
                            }
                            size = Some(bg_size(&s).map_err(|_| "after `/` write a size such as cover, contain or 100% 50%")?);
                        }
                        Tok::Ident(i) if matches!(i.as_str(), "repeat" | "no-repeat" | "repeat-x" | "repeat-y") => rep.push(t.clone()),
                        Tok::Ident(i) if matches!(i.as_str(), "left" | "right" | "top" | "bottom" | "center") => pos.push(t.clone()),
                        Tok::Ident(i) if i == "none" => {}
                        Tok::Ident(i) if i == "fixed" || i == "scroll" => {}
                        Tok::Dim(..) | Tok::Num(_) => pos.push(t.clone()),
                        Tok::Func(f, _) if is_math(f) => pos.push(t.clone()),
                        t if n + 1 == layers.len() => out[0].1 = parse_col(t)?,
                        t => return Err(format!("`{}`: only the last background layer can have a color", show_tok(t))),
                    }
                }
                if let Some(i) = img {
                    image_l.push(i);
                    size_l.push(size.unwrap_or(Val::func("pair", vec![AUTO, AUTO])));
                    pos_l.push(if pos.is_empty() { init[BACKGROUND_POSITION].items()[0].clone() } else { position(&pos)? });
                    rep_l.push(if rep.is_empty() { Val::Kw("repeat") } else { bg_repeats(&rep)?.items()[0].clone() });
                }
            }
            if !image_l.is_empty() {
                for (i, l) in [image_l, size_l, pos_l, rep_l].into_iter().enumerate() {
                    out[i + 1].1 = Val::list(l);
                }
            }
            Ok(out)
        }
        "border-image" => {
            if is_kw(t, "none") {
                return Ok(each(vec![NONE, init[BORDER_IMAGE_SLICE].clone(), AUTO]));
            }
            let (src, rest) = t.split_first().ok_or("")?;
            let parts: Vec<Vec<Tok>> = rest.split(|t| *t == Tok::Delim('/')).map(|p| p.iter().filter(|t| ident(t).as_deref() != Some("stretch")).cloned().collect()).collect();
            if let Some(i) = rest.iter().find_map(|t| ident(t).filter(|i| matches!(i.as_str(), "repeat" | "round" | "space"))) {
                return Err(format!("`{i}` is not supported; border images are stretched"));
            }
            let s = parts.first().filter(|p| !p.is_empty()).ok_or("write border-image: url(\"frame.png\") 8 fill / 8px")?;
            Ok(each(vec![
                Val::list(vec![image(std::slice::from_ref(src))?]),
                slice(s).map_err(|_| "the slice is 1 to 4 plain numbers in image pixels, and optionally `fill`")?,
                match parts.get(1) {
                    Some(w) if !w.is_empty() => four_lens(w)?,
                    _ => AUTO,
                },
            ]))
        }
        "font" => {
            let mut out = each(vec![Val::Kw("normal"), Val::Num(400.0), Val::px(16.0), Val::Num(1.25), Val::Str("sans-serif".into())]);
            let size = t.iter().position(|t| matches!(t, Tok::Dim(..))).ok_or("write `font: bold 20px \"Family\"`; the size is missing")?;
            for t in &t[..size] {
                match ident(t).as_deref() {
                    Some("italic") => out[0].1 = Val::Kw("italic"),
                    Some("normal") => {}
                    _ => out[1].1 = weight(std::slice::from_ref(t)).map_err(|_| format!("unexpected `{}` before the font size", show_tok(t)))?,
                }
            }
            out[2].1 = parse_len(&t[size])?;
            let mut rest = &t[size + 1..];
            if let [Tok::Delim('/'), h, r @ ..] = rest {
                out[3].1 = line_height(std::slice::from_ref(h))?;
                rest = r;
            }
            out[4].1 = family(rest).map_err(|_| "the font family is missing after the size")?;
            Ok(out)
        }
        "container" => {
            let (n, k) = match t.iter().position(|t| *t == Tok::Delim('/')) {
                Some(i) => (&t[..i], &t[i + 1..]),
                None => (t, &[][..]),
            };
            Ok(each(vec![longhand(CONTAINER_NAME, n)?, if k.is_empty() { Val::Kw("inline-size") } else { longhand(CONTAINER_TYPE, k)? }]))
        }
        "text-decoration" | "list-style" => Ok(vec![(to[0], longhand(to[0], t)?)]),
        "transition" => {
            if is_kw(t, "none") {
                return Ok(each(vec![NONE, init[TRANSITION_DURATION].clone(), init[TRANSITION_TIMING].clone(), init[TRANSITION_DELAY].clone()]));
            }
            let mut cols = vec![vec![]; 4];
            for part in commas(t) {
                let mut row = vec![Val::Kw("all"), Val::Num(0.0), Val::Kw("ease"), Val::Num(0.0)];
                let mut times = 0;
                for t in part {
                    if let Ok(s) = parse_time(t) {
                        row[if times == 0 { 1 } else { 3 }] = Val::Num(s);
                        times += 1;
                    } else if let Ok(e) = easing(t) {
                        row[2] = e;
                    } else {
                        row[0] = transition_props(std::slice::from_ref(t))?.items().first().cloned().unwrap_or(NONE);
                    }
                }
                row.into_iter().enumerate().for_each(|(i, v)| cols[i].push(v));
            }
            Ok(each(cols.into_iter().map(Val::list).collect()))
        }
        "animation" => {
            let mut cols = vec![vec![]; 8];
            for part in commas(t) {
                let mut row = vec![NONE, Val::Num(0.0), Val::Kw("ease"), Val::Num(0.0), Val::Num(1.0), Val::Kw("normal"), Val::Kw("none"), Val::Kw("running")];
                let mut times = 0;
                for t in part {
                    let one = std::slice::from_ref(t);
                    if let Ok(s) = parse_time(t) {
                        row[if times == 0 { 1 } else { 3 }] = Val::Num(s);
                        times += 1;
                    } else if let Ok(e) = easing(t) {
                        row[2] = e;
                    } else if let Ok(c) = counts(one) {
                        row[4] = c.items()[0].clone();
                    } else {
                        match ident(t).as_deref() {
                            Some(k @ ("normal" | "reverse" | "alternate" | "alternate-reverse")) => row[5] = Val::Kw(intern(k)),
                            Some(k @ ("forwards" | "backwards" | "both")) => row[6] = Val::Kw(intern(k)),
                            Some(k @ ("running" | "paused")) => row[7] = Val::Kw(intern(k)),
                            Some("none") => {}
                            Some(_) if row[0] == NONE => row[0] = names(one)?.items()[0].clone(),
                            _ => return Err(format!("unexpected `{}`", show_tok(t))),
                        }
                    }
                }
                row.into_iter().enumerate().for_each(|(i, v)| cols[i].push(v));
            }
            Ok(each(cols.into_iter().map(Val::list).collect()))
        }
        _ => unreachable!("every shorthand is handled"),
    }
}

/// Progress 0..1 through an easing, from arithmetic only, so every platform agrees.
pub fn ease(e: &Val, t: f32) -> f32 {
    let bezier = |x1: f32, y1: f32, x2: f32, y2: f32| {
        let at = |a: f32, b: f32, s: f32| {
            let r = 1.0 - s;
            3.0 * r * r * s * a + 3.0 * r * s * s * b + s * s * s
        };
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        for _ in 0..24 {
            let mid = (lo + hi) / 2.0;
            if at(x1, x2, mid) < t { lo = mid } else { hi = mid }
        }
        at(y1, y2, (lo + hi) / 2.0)
    };
    if t <= 0.0 || t >= 1.0 {
        return t.clamp(0.0, 1.0);
    }
    match e {
        Val::Kw("linear") => t,
        Val::Kw("ease-in") => bezier(0.42, 0.0, 1.0, 1.0),
        Val::Kw("ease-out") => bezier(0.0, 0.0, 0.58, 1.0),
        Val::Kw("ease-in-out") => bezier(0.42, 0.0, 0.58, 1.0),
        Val::Func("cubic-bezier", a) => bezier(a[0].num(), a[1].num(), a[2].num(), a[3].num()),
        Val::Func("steps", a) => (t * a[0].num()).floor() / a[0].num(),
        _ => bezier(0.25, 0.1, 0.25, 1.0),
    }
}
