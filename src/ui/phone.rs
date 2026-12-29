use gpui::{div, prelude::*, px, rgb, ClickEvent, Context, Div};

use super::app::AppView;
use super::widgets::{self, badge_soft, BtnKind};
use crate::phone_mic::DEFAULT_PORT;

impl AppView {
    fn render_qr(&self) -> Option<Div> {
        let (_, matrix) = self.phone_qr.as_ref()?;
        let n = matrix.len();
        if n == 0 {
            return None;
        }
        let module = if n <= 29 { 5.0 } else { 4.0 };
        let mut grid = div()
            .flex()
            .flex_col()
            .p_3()
            .rounded_lg()
            .bg(rgb(0xFFFFFF));
        for row in matrix {
            let mut r = div().flex().flex_row();
            for &dark in row {
                r = r.child(
                    div()
                        .w(px(module))
                        .h(px(module))
                        .flex_none()
                        .bg(rgb(if dark { 0x0B0F12 } else { 0xFFFFFF })),
                );
            }
            grid = grid.child(r);
        }
        Some(grid)
    }

    pub fn render_phone(&mut self, cx: &mut Context<Self>) -> Div {
        let p = self.palette;
        let running = self.phone.running;
        let recording = self.phone.recording;
        let url = self.phone.url.clone();
        let port = if self.phone.port == 0 {
            DEFAULT_PORT
        } else {
            self.phone.port
        };
        let mut col = div().flex().flex_col().gap_4().w_full();

        let status_badge = if running {
            badge_soft("Server running", p.success)
        } else {
            badge_soft("Server stopped", p.muted_fg)
        };

        let toggle_btn = widgets::btn(
            "phone-toggle",
            if running {
                "Stop server"
            } else {
                "Start server"
            },
            if running {
                BtnKind::DangerGhost
            } else {
                BtnKind::Primary
            },
            &p,
            cx.listener(|this, _: &ClickEvent, _, cx| {
                this.svc.phone_toggle();
                cx.notify();
            }),
        );

        let mut head = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(widgets::section_title("Phone microphone server", &p))
                    .child(status_badge),
            )
            .child(widgets::text(
                "Use your phone as a wireless microphone. Your phone and this PC must be on the same Wi-Fi network.",
                12.5,
                p.muted_fg,
            ))
            .child(div().flex().items_center().gap_2().child(toggle_btn));

        if running {
            let url_for_copy = url.clone();
            let mut running_col = div()
                .flex()
                .flex_col()
                .gap_4()
                .pt_2()
                .child(widgets::divider(&p))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(widgets::bold("Open this address on your phone", 12.5, p.fg))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .h(px(38.))
                                        .px_3()
                                        .rounded_md()
                                        .bg(rgb(p.secondary))
                                        .border_1()
                                        .border_color(rgb(p.border))
                                        .font_family("Consolas")
                                        .text_size(px(14.))
                                        .text_color(rgb(p.accent))
                                        .child(url.clone()),
                                )
                                .child(widgets::btn(
                                    "phone-copy-url",
                                    "Copy",
                                    BtnKind::Secondary,
                                    &p,
                                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        if !url_for_copy.is_empty() {
                                            this.svc.copy_text(&url_for_copy);
                                            this.push_local_toast(
                                                "Copied",
                                                "Phone mic address copied.",
                                                "success",
                                                cx,
                                            );
                                        }
                                    }),
                                )),
                        ),
                );

            let mut connect_area = div().flex().items_center().gap_5();
            if let Some(qr) = self.render_qr() {
                connect_area = connect_area.child(qr);
            }
            connect_area = connect_area.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .flex_1()
                    .min_w(px(0.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(widgets::bold("Scan with your phone camera", 13.0, p.fg)),
                    )
                    .child(widgets::text(
                        "Or type the address into your phone browser. The first time, your phone will warn about the certificate. Choose Advanced, then Continue - this is expected for a local connection.",
                        12.0,
                        p.muted_fg,
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .p_3()
                            .rounded_md()
                            .bg(rgb(if recording { p.warning } else { p.accent }).opacity(0.12))
                            .border_1()
                            .border_color(rgb(if recording { p.warning } else { p.accent }).opacity(0.35))
                            .child(
                                div()
                                    .size(px(8.))
                                    .rounded_full()
                                    .bg(rgb(if recording { p.warning } else { p.accent })),
                            )
                            .child(widgets::text(
                                if recording {
                                    "Recording from phone... release the button on your phone to send."
                                } else {
                                    "Waiting for your phone. Keep this page open and start the server while you dictate."
                                },
                                12.0,
                                if recording { p.warning } else { p.fg },
                            )),
                    ),
            );
            running_col = running_col.child(connect_area);
            head = head.child(running_col);
        }

        col = col.child(widgets::card(&p).child(head));

        let steps = widgets::card(&p)
            .child(widgets::section_title("How it works", &p))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(widgets::text(
                        "1. Press Start server above.",
                        12.5,
                        p.fg,
                    ))
                    .child(widgets::text(
                        "2. Open the address or QR code on your phone.",
                        12.5,
                        p.fg,
                    ))
                    .child(widgets::text(
                        "3. Hold the microphone button on the phone page, speak, then release.",
                        12.5,
                        p.fg,
                    ))
                    .child(widgets::text(
                        "4. The audio is transcribed on this PC and copied to your clipboard. It also appears in Captures.",
                        12.5,
                        p.fg,
                    )),
            )
            .child(widgets::divider(&p))
            .child(widgets::text(
                format!(
                    "The server listens on port {} using a private local certificate. Audio only travels over your own local network and is never uploaded to the internet.",
                    port
                ),
                12.0,
                p.muted_fg,
            ));
        col = col.child(steps);

        super::app::page_scroll("scroll-phone", col)
    }
}
