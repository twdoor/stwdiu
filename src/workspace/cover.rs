use stwdiu_ui::layout::column;
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
};

use stwdiu_ui::theme::ActiveTheme;
use gpui::{
    App, Bounds, BoxShadow, Div, FontWeight, Hsla, IntoElement, ObjectFit, PathBuilder, RenderOnce,
    Window, black, canvas, div, fill, img, linear_color_stop, linear_gradient, point, prelude::*,
    px, rgb, size, white,
};

use stwdiu_ui::surfaces::{Reveal, page_radius};
use super::{
    markdown_images::load_local_picture,
    view::display_name,
};
use stwdiu_ui::theme::corner_radius;

pub(super) const BOOK_WIDTH: f32 = 148.;
pub(super) const BOOK_HEIGHT: f32 = 200.;

#[derive(Clone, Copy)]
pub(super) struct Cover {
    ink: Hsla,
    seed: u64,
}

impl Cover {
    pub fn new(path: &Path, color: Option<u32>, cx: &App) -> Self {
        let mut hash = DefaultHasher::new();
        path.hash(&mut hash);
        let seed = hash.finish();
        let ink = color.map_or_else(
            || {
                let mut ink = cx.theme().colors.accent;
                ink.h = (ink.h + [0., 0.11, 0.32, 0.50, 0.68, 0.85][(seed % 6) as usize]) % 1.;
                ink
            },
            |color| rgb(color).into(),
        );
        Self { ink, seed }
    }

    pub fn banner(self, paper: Hsla, image: Option<PathBuf>, cx: &App) -> impl IntoElement + use<> {
        let colors = &cx.theme().colors;
        let ink = colors.fg.blend(self.ink.opacity(0.65));
        CoverArt {
            image,
            banner: true,
            paper,
            generated: self
                .landscape(paper, ink, colors.accent, true)
                .into_any_element(),
        }
    }

    // Draw the same little landscape on a binding and on its open vault.
    // The lines are in page coordinates so they stay crisp at any display scale.
    fn landscape(self, paper: Hsla, ink: Hsla, sun: Hsla, wide: bool) -> impl IntoElement + use<> {
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let width = f32::from(bounds.size.width);
                let height = f32::from(bounds.size.height);
                if width < 1. || height < 1. {
                    return;
                }
                let at = |x: f32, y: f32| bounds.origin + point(px(width * x), px(height * y));
                let phase = ((self.seed >> 8) % 80) as f32 * 0.07;
                let sun_x = 0.54 + 0.13 * phase.cos();
                let sun_y = 0.31 + 0.06 * phase.sin();
                let center = at(sun_x, sun_y);
                let radius = px(height * 0.123);
                let circle = |r| Bounds::new(center - point(r, r), size(r * 2., r * 2.));
                let crescent = self.seed & 0x80 != 0;
                window.paint_quad(
                    fill(circle(radius * 1.45), sun.opacity(0.09)).corner_radii(radius * 1.45),
                );
                window.paint_quad(fill(circle(radius), sun.opacity(0.91)).corner_radii(radius));
                if crescent {
                    let mut shadow = circle(radius * 0.91);
                    shadow.origin += point(radius * 0.46, -radius * 0.27);
                    window.paint_quad(
                        fill(shadow, paper.blend(sun.opacity(0.09))).corner_radii(radius),
                    );
                }

                let mut sky = PathBuilder::fill();
                for (x, y, r) in [
                    (0.22, 0.18, 2.),
                    (0.32, 0.31, 1.),
                    (0.78, 0.09, 1.3),
                    (0.87, 0.27, 2.),
                    (0.09, 0.32, 1.),
                ] {
                    if (x - sun_x).abs() * width < f32::from(radius) * 1.65 {
                        continue;
                    }
                    let p = at(x, y);
                    let star = |dx, dy| p + point(px(dx), px(dy));
                    sky.add_polygon(
                        &[
                            star(0., -r * 1.6),
                            star(r * 0.3, -r * 0.3),
                            star(r, 0.),
                            star(r * 0.3, r * 0.3),
                            star(0., r * 1.6),
                            star(-r * 0.3, r * 0.3),
                            star(-r, 0.),
                            star(-r * 0.3, -r * 0.3),
                        ],
                        true,
                    );
                }
                if let Ok(path) = sky.build() {
                    window.paint_path(path, sun.opacity(0.85));
                }

                // Successive ridges obscure the ones behind them. Fine contours
                // converge towards the valley instead of stretching with the banner.
                let steps = (width / 2.5).clamp(36., 140.) as usize;
                for (layer, tone) in [0.26, 0.17, 0.07].into_iter().enumerate() {
                    let mut edge = PathBuilder::stroke(px(0.95));
                    let mut land = PathBuilder::fill();
                    let mut contours = PathBuilder::stroke(px(0.65));
                    let ridge = |x: f32| {
                        let k = layer as f32;
                        let shift = phase + k * 2.65;
                        let crags =
                            (x * 39. + shift).sin() * 0.013 + (x * 86. + shift).cos() * 0.009;
                        let distance = (x - sun_x).abs();
                        let y = 0.59 + k * 0.152 - distance * 0.40
                            + (x * 9. + shift).sin() * 0.098
                            + (x * 18. - shift).cos() * 0.037
                            + crags;
                        if wide {
                            let taper = (x * 3.).min((1. - x) * 5.).clamp(0., 1.);
                            1. - (1. - y) * taper * taper * (3. - 2. * taper)
                        } else {
                            y
                        }
                    };
                    land.move_to(at(0., 1.));
                    edge.move_to(at(0., ridge(0.)));
                    for i in 0..=steps {
                        let x = i as f32 / steps as f32;
                        let p = at(x, ridge(x));
                        land.line_to(p);
                        edge.line_to(p);
                    }
                    land.line_to(at(1., 1.));
                    land.close();
                    for line in 1..=5 {
                        let mut drawing = false;
                        for i in 0..=steps {
                            let x = i as f32 / steps as f32;
                            let y = ridge(x);
                            let offset = line as f32 * (0.026 + 0.045 * (x - sun_x).abs());
                            if y + offset >= 1. {
                                drawing = false;
                                continue;
                            }
                            let p = at(x, y + offset);
                            if drawing {
                                contours.line_to(p);
                            } else {
                                contours.move_to(p);
                            }
                            drawing = true;
                        }
                    }
                    if let Ok(path) = land.build() {
                        window.paint_path(path, paper.blend(ink.opacity(tone)));
                    }
                    if let Ok(path) = edge.build() {
                        window.paint_path(path, ink.opacity(0.68));
                    }
                    if let Ok(path) = contours.build() {
                        window.paint_path(path, ink.opacity(0.32));
                    }
                }
            },
        )
        .size_full()
    }
}

#[derive(IntoElement)]
struct CoverArt {
    image: Option<PathBuf>,
    banner: bool,
    paper: Hsla,
    generated: gpui::AnyElement,
}

impl RenderOnce for CoverArt {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Some(file) = self.image else {
            return self.generated;
        };
        let Some(Ok((image, _))) = load_local_picture("vault-cover".into(), file, window, cx)
        else {
            return self.generated;
        };
        let radius = if self.banner {
            page_radius(cx)
        } else {
            corner_radius(cx)
        };
        let (angle, color) = if self.banner {
            (90., self.paper)
        } else {
            (180., black().opacity(0.82))
        };
        div()
            .debug_selector(|| "custom-vault-cover".into())
            .relative()
            .size_full()
            .overflow_hidden()
            .child(
                img(image)
                    .debug_selector(|| "vault-cover-bitmap".into())
                    .absolute()
                    .inset_0()
                    .size_full()
                    .max_w_full()
                    .max_h_full()
                    .object_fit(ObjectFit::Cover)
                    .rounded(radius)
                    .when(!self.banner, |art| art.rounded_l(radius / 2.)),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(radius)
                    .when(!self.banner, |art| art.rounded_l(radius / 2.))
                    .bg(linear_gradient(
                        angle,
                        linear_color_stop(color, 0.18),
                        linear_color_stop(color.alpha(0.), 0.9),
                    )),
            )
            .into_any_element()
    }
}

#[derive(IntoElement)]
pub(super) struct Book {
    title: String,
    cover: Cover,
    image: Option<PathBuf>,
    current: bool,
}

impl Book {
    pub fn new(
        path: &Path,
        color: Option<u32>,
        image: Option<PathBuf>,
        current: bool,
        cx: &App,
    ) -> Self {
        Self {
            title: display_name(path),
            cover: Cover::new(path, color, cx),
            image,
            current,
        }
    }

    pub fn face(self, lift: f32, cx: &App) -> Div {
        let theme = cx.theme();
        let colors = &theme.colors;
        let mut cloth = self.cover.ink;
        cloth.s = (cloth.s * 1.18).min(0.46);
        cloth.l = 0.26 + lift * 0.045;
        let foil = white().blend(self.cover.ink.opacity(0.4));
        let ribbon =
            white().blend(
                colors
                    .accent
                    .opacity(if theme.is_dark() { 0.88 } else { 0.48 }),
            );
        let shade = |angle, a: Hsla, b: Hsla| {
            linear_gradient(angle, linear_color_stop(a, 0.), linear_color_stop(b, 1.))
        };
        let corners = corner_radius(cx);
        let shadow = BoxShadow::new(
            px(0.),
            px(3. + lift * 4.),
            black().opacity(if theme.is_dark() { 0.4 } else { 0.23 }),
        )
        .blur_radius(px(6. + lift * 7.));
        column()
            .relative()
            .when(!cx.reduce_motion(), |book| book.top(px(-lift * 5.)))
            .w(px(BOOK_WIDTH))
            .h(px(BOOK_HEIGHT))
            .rounded(corners)
            .rounded_l(corners / 2.)
            .shadow(vec![shadow])
            .bg(shade(180., cloth.blend(white().opacity(0.06)), cloth))
            .child(
                div().absolute().inset_0().child(CoverArt {
                    image: self.image,
                    banner: false,
                    paper: cloth,
                    generated: div()
                        .absolute()
                        .left(px(12.))
                        .right_0()
                        .bottom(px(7.))
                        .h(px(83.))
                        .child(self.cover.landscape(cloth, foil, foil, false))
                        .into_any_element(),
                }),
            )
            .child(
                div()
                    .absolute()
                    .left(px(2.))
                    .top_0()
                    .bottom_0()
                    .w(px(10.))
                    .bg(shade(90., white().opacity(0.14), black().opacity(0.25))),
            )
            .child(
                div()
                    .absolute()
                    .left(px(12.))
                    .top_0()
                    .bottom_0()
                    .w(px(1.))
                    .bg(white().opacity(0.16)),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(14.))
                    .w(px(8.))
                    .bg(shade(90., black().opacity(0.10), black().alpha(0.))),
            )
            .child(
                div()
                    .absolute()
                    .left(px(12.))
                    .right(px(1.))
                    .h(px(2.))
                    .bottom(px(4.))
                    .bg(foil.opacity(0.58)),
            )
            .child(
                column()
                    .relative()
                    .pl(px(24.))
                    .pr_3()
                    .pt(px(22.))
                    .gap_3()
                    .child(div().w(px(26.)).h(px(1.)).bg(foil.opacity(0.85)))
                    .child(
                        div()
                            .font_family(theme.font_family.clone())
                            .text_color(white().blend(foil.opacity(0.35)))
                            .text_size(px(if self.title.chars().count() > 25 {
                                16.
                            } else {
                                18.
                            }))
                            .line_height(px(23.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .overflow_hidden()
                            .line_clamp(3)
                            .child(self.title),
                    ),
            )
            .when(self.current, |book| {
                book.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            let mut bookmark = PathBuilder::fill();
                            let mut middle = bounds.bottom_left();
                            middle.x = bounds.center().x;
                            middle.y -= px(4.);
                            bookmark.add_polygon(
                                &[
                                    bounds.origin,
                                    bounds.top_right(),
                                    bounds.bottom_right(),
                                    middle,
                                    bounds.bottom_left(),
                                ],
                                true,
                            );
                            if let Ok(path) = bookmark.build() {
                                window.paint_path(path, ribbon);
                            }
                        },
                    )
                    .absolute()
                    .top_0()
                    .right(px(17.))
                    .w(px(13.))
                    .h(px(26.)),
                )
            })
    }
}

impl RenderOnce for Book {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let lift = window.use_keyed_state("cover-lift", cx, |_, _| Reveal::default());
        let (amount, moving) = lift.read(cx).position(cx);
        if moving {
            window.request_animation_frame();
        }
        // The hit area remains on the shelf as the binding lifts.
        div()
            .id("cover")
            .size_full()
            .on_hover(move |hovered, _, cx| {
                lift.update(cx, |motion, cx| {
                    if motion.set(*hovered, cx) {
                        cx.notify();
                    }
                });
            })
            .child(self.face(amount, cx))
    }
}
