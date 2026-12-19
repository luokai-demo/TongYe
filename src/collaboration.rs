use super::*;
use tongye_rust::service::text;
use ui::*;
impl Desk {
    pub fn space_label(&self) -> &'static str {
        if self.team_view {
            "团队空间"
        } else {
            "个人空间"
        }
    }
    pub fn team_panel(&self, cx: &Cx) -> Div {
        let p = self.ink();
        let t = &self.team;
        let lan = t["enabled"] == true;
        let joined = t["joined"] == true;
        let button = |name: &'static str, op: &'static str, value: V| {
            btn(name, None, name, Action::Desktop(op.into(), value), cx).map(|d| tinted(d, p))
        };
        let mut body = col()
            .gap_3()
            .child(
                row()
                    .gap_2()
                    .rounded(px(14.))
                    .p_3()
                    .bg(rgb(p.bg))
                    .child(icon(I::Network, 17., if lan { p.success() } else { p.dim }))
                    .child("局域网协作")
                    .child(gap())
                    .child(switch(
                        "lan-control",
                        "",
                        lan,
                        Action::Desktop("team.set_enabled".into(), json!({"enabled":!lan})),
                        cx,
                    )),
            )
            .when(!text(&t["message"]).is_empty(), |v| {
                v.child(label(text(&t["message"]).to_string(), 13., p.dim))
            })
            .when(joined, |v| {
                v.child(button(
                    if self.team_view {
                        "切换至个人空间"
                    } else {
                        "切换至团队空间"
                    },
                    "app.set_space",
                    json!({"space":if self.team_view{"personal"}else{"team"}}),
                ))
            });
        if t["teamCleanup"] == true {
            return body.child(button("重试退出清理", "team.retry_cleanup", json!({})));
        }
        if joined {
            let updates = &t["updates"];
            if let Some(v) = updates["version"].as_str() {
                body = body.child(
                    col()
                        .gap_2()
                        .p_3()
                        .rounded(px(14.))
                        .bg(rgb(p.bg))
                        .child(label(
                            format!(
                                "{}  {v}  ·  {} / {} MiB",
                                match text(&updates["state"]) {
                                    "failed" => "下载失败",
                                    "ready" => "已验证更新",
                                    _ => "可用更新",
                                },
                                updates["received"].as_u64().unwrap_or(0) / 1048576,
                                updates["size"].as_u64().unwrap_or(0) / 1048576
                            ),
                            14.,
                            p.text,
                        ))
                        .child(
                            div()
                                .w_full()
                                .h(px(5.))
                                .rounded_full()
                                .bg(rgb(p.line))
                                .child(
                                    div().h_full().rounded_full().bg(rgb(p.accent)).w(relative(
                                        (updates["received"].as_u64().unwrap_or(0) as f32
                                            / updates["size"].as_u64().unwrap_or(1).max(1) as f32)
                                            .min(1.),
                                    )),
                                ),
                        )
                        .child(if updates["state"] == "ready" {
                            btn(
                                "install",
                                None,
                                "安装已验证的更新",
                                Action::TeamConfirm(
                                    "updates.install".into(),
                                    json!({"noticeId":updates["noticeId"],"confirmInstall":true}),
                                    format!("同页将退出并安装版本 {v}，请先保存正在编辑的内容。"),
                                ),
                                cx,
                            )
                            .map(|d| tinted(d, p))
                        } else {
                            let title = match text(&updates["state"]) {
                                "pending" => "等待来源",
                                "downloading" => "正在下载",
                                "verifying" => "正在校验",
                                "failed" => "重试下载",
                                _ => "下载更新",
                            };
                            if matches!(title, "下载更新" | "重试下载") {
                                button(title, "updates.fetch", json!({}))
                            } else {
                                row().id("progress").child(label(title, 13., p.dim))
                            }
                        }),
                );
            }
            body = body
                .child(label(
                    format!("成员   ·   密钥代次 {}", t["keyGeneration"]),
                    15.,
                    p.text,
                ))
                .children(
                    t["members"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .enumerate()
                        .map(|(i, m)| {
                            row()
                                .id(i)
                                .gap_2()
                                .child(dot(if m["online"] == true {
                                    p.success()
                                } else {
                                    p.dim
                                }))
                                .child(
                                    label(
                                        format!(
                                            "{}   {}",
                                            if m["local"] == true {
                                                "本机"
                                            } else {
                                                m["name"].as_str().unwrap_or("成员")
                                            },
                                            text(&m["key"]).chars().take(14).collect::<String>()
                                        ),
                                        13.,
                                        p.text,
                                    )
                                    .flex_1()
                                    .min_w_0()
                                    .truncate(),
                                )
                                .when(m["local"] != true, |d| {
                                    d.child(
                                        btn(
                                            "revoke",
                                            None,
                                            "撤销",
                                            Action::TeamConfirm(
                                                "team.revoke".into(),
                                                json!({"key":m["key"],"confirm":true}),
                                                format!(
                                                    "「{}」将失去团队访问权限，同时会轮换团队密钥。\n设备标识前 14 位为 {}",
                                                    m["name"].as_str().unwrap_or("成员"),
                                                    text(&m["key"]).chars().take(14).collect::<String>()
                                                ),
                                            ),
                                            cx,
                                        )
                                        .text_color(rgb(p.danger())),
                                    )
                                })
                        }),
                )
                .child(
                    row()
                        .gap_2()
                        .child(button("生成邀请", "team.invite", json!({})))
                        .child(button("查看邀请", "team.invitation", json!({}))),
                )
                .when(!self.invitation.is_empty(), |d| {
                    d.child(label(self.invitation.clone(), 12., p.accent))
                        .child(btn(
                            "copy-invite",
                            Some(I::Copy),
                            "复制一次性邀请码",
                            Action::CopyText(self.invitation.clone()),
                            cx,
                        ))
                })
                .child(
                    row()
                        .child(button("续期证书", "team.renew_certificate", json!({})))
                        .child(btn(
                            "rotate",
                            None,
                            "轮换密钥",
                            Action::TeamConfirm(
                                "team.rotate_key".into(),
                                json!({"generation":t["keyGeneration"],"confirm":true}),
                                "已授权成员将使用新密钥，旧密钥将失效。".into(),
                            ),
                            cx,
                        )),
                );
        } else if t["teamId"].is_null() {
            if lan {
                body = body
                    .child(
                        group("创建团队", I::Layers, p)
                            .child(label("生成一次性邀请码，有效期为 10 分钟。", 13., p.dim))
                            .child(button("创建团队并生成邀请", "team.invite", json!({}))),
                    )
                    .child(
                        group("加入已有团队", I::UserRound, p)
                            .child(Input::new(&self.team_code))
                            .child(if t["joining"] == true {
                                button("取消加入", "team.cancel_join", json!({}))
                            } else {
                                button("加入团队", "team.join", json!({}))
                            }),
                    );
            } else {
                body = body.child(
                    col()
                        .py_8()
                        .gap_3()
                        .items_center()
                        .child(
                            row()
                                .size(px(54.))
                                .rounded_full()
                                .justify_center()
                                .bg(rgb(p.soft))
                                .child(icon(I::Layers, 26., p.accent)),
                        )
                        .child(label("连接团队设备", 16., p.text).font_weight(FontWeight::SEMIBOLD))
                        .child(label(
                            "开启局域网后，即可创建团队或使用邀请码加入。",
                            13.,
                            p.dim,
                        )),
                );
            }
        }
        if t["teamId"].is_string() {
            body=body.child(btn("leave",Some(I::Trash),"退出团队",Action::TeamConfirm("team.leave".into(),json!({"teamId":t["teamId"],"confirmDelete":true}),"退出团队将移除本机团队任务、附件、草稿及未同步内容。个人资料和其他成员的副本保留。".into()),cx).text_color(rgb(p.danger())));
        }
        body
    }
}
