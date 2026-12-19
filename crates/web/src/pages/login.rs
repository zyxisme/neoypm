use crate::api;
use crate::components::Icon;
use crate::store::AppCtx;
use gloo_timers::future::TimeoutFuture;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::hooks::{use_navigate, use_query_map};
use shared::UserProfile;

fn native_alert(message: &str) {
    if let Some(window) = web_sys::window() {
        let _ = window.alert_with_message(message);
    }
}

/// Render the NetEase QR login URL as an SVG data URL, matching upstream's
/// blue-on-transparent QRCode.toString() output.
fn make_qr_svg(url: &str) -> Option<String> {
    use qrcode::render::svg;
    let code = qrcode::QrCode::new(url.as_bytes()).ok()?;
    let svg_xml = code
        .render::<svg::Color>()
        .min_dimensions(192, 192)
        .dark_color(svg::Color("#335eea"))
        .light_color(svg::Color("#00000000"))
        .quiet_zone(false)
        .build();
    Some(format!(
        "data:image/svg+xml;utf8,{}",
        crate::api::encode_component(&svg_xml)
    ))
}

fn valid_email(email: &str) -> bool {
    // Same expression as upstream validateEmail.
    let mut parts = email.split('@');
    let Some(local) = parts.next() else {
        return false;
    };
    let Some(domain) = parts.next() else {
        return false;
    };
    if parts.next().is_some() || local.is_empty() || domain.is_empty() {
        return false;
    }
    if local
        .chars()
        .any(|c| c.is_whitespace() || "<>[](),;:\"".contains(c))
    {
        return false;
    }
    if domain.starts_with('[') && domain.ends_with(']') {
        let inner = &domain[1..domain.len() - 1];
        let octets: Vec<&str> = inner.split('.').collect();
        return octets.len() == 4 && octets.iter().all(|o| o.parse::<u8>().is_ok());
    }
    let mut labels = domain.split('.');
    let mut last = "";
    for label in labels.by_ref() {
        if label.is_empty() || !label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return false;
        }
        last = label;
    }
    last.len() >= 2
}

#[component]
pub fn LoginPage() -> impl IntoView {
    let navigate = use_navigate();
    let active_card = RwSignal::new(0u8);
    let n1 = navigate.clone();
    let n2 = navigate.clone();
    view! {
        <div class="login">
            <div class="section-1">
                <img src="/img/logos/yesplaymusic.png" alt="" />
                <Icon name="x" />
                <img src="/img/logos/netease-music.png" alt="" />
            </div>
            <div class="section-2">
                <div
                    class="card"
                    on:mouseenter=move |_| active_card.set(1)
                    on:mouseleave=move |_| active_card.set(0)
                    on:click=move |_| n1("/login/account", Default::default())
                >
                    <div class="container" class:active=move || active_card.get() == 1>
                        <div class="title-info">
                            <div class="title">"登录网易云账号"</div>
                            <div class="info">"可访问全部数据"</div>
                        </div>
                        <Icon name="arrow-right" />
                    </div>
                </div>
                <div
                    class="card"
                    on:mouseenter=move |_| active_card.set(2)
                    on:mouseleave=move |_| active_card.set(0)
                    on:click=move |_| n2("/login/username", Default::default())
                >
                    <div class="container" class:active=move || active_card.get() == 2>
                        <div class="title-info">
                            <div class="title">"搜索网易云账号"</div>
                            <div class="info">"只能读取账号公开数据"</div>
                        </div>
                        <Icon name="arrow-right" />
                    </div>
                </div>
            </div>
        </div>
    }
}

#[component]
pub fn LoginAccountPage() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let navigate = use_navigate();
    let query = use_query_map();
    let initial_mode = query
        .get_untracked()
        .get("mode")
        .filter(|m| matches!(m.as_str(), "phone" | "email" | "qrCode"))
        .unwrap_or_else(|| "qrCode".to_string());
    let mode = RwSignal::new(initial_mode);
    let processing = RwSignal::new(false);
    let country_code = RwSignal::new("+86".to_string());
    let phone = RwSignal::new(String::new());
    let email = RwSignal::new(String::new());
    let password = RwSignal::new(String::new());
    let input_focus = RwSignal::new(String::new());
    let qr_image = RwSignal::new(String::new());
    let qr_info = RwSignal::new("打开网易云音乐APP扫码登录".to_string());
    let alive = RwSignal::new(true);
    on_cleanup(move || alive.set(false));

    // QR login flow.
    {
        let ctx = ctx.clone();
        let navigate = navigate.clone();
        spawn_local(async move {
            // The component can be torn down (login via phone, navigation)
            // while a QR request is in flight; writing to its signals then
            // panics with "reactive value that has already been disposed".
            macro_rules! live {
                () => {
                    alive.get_untracked()
                };
            }
            let set_info = |text: String| {
                if live!() {
                    qr_info.set(text);
                }
            };
            let fetch_qr = || async {
                let mut last_err = String::new();
                for _ in 0..3 {
                    if !live!() {
                        return None;
                    }
                    match api::qr_key().await {
                        Ok(key) => match api::qr_create(&key).await {
                            Ok((url, img)) => {
                                if !live!() {
                                    return None;
                                }
                                let rendered =
                                    make_qr_svg(&url).or_else(|| (!img.is_empty()).then_some(img));
                                if let Some(image) = rendered {
                                    qr_image.set(image);
                                }
                                if url.is_empty() {
                                    set_info("二维码生成失败".to_string());
                                }
                                return Some(key);
                            }
                            Err(e) => last_err = e,
                        },
                        Err(e) => last_err = e,
                    }
                    TimeoutFuture::new(1200).await;
                }
                set_info(format!("获取二维码失败：{last_err}"));
                None
            };

            let mut key = fetch_qr().await.unwrap_or_default();
            while live!() {
                TimeoutFuture::new(1000).await;
                if !live!() {
                    break;
                }
                if mode.get_untracked() != "qrCode" {
                    continue;
                }
                if key.is_empty() {
                    key = fetch_qr().await.unwrap_or_default();
                    continue;
                }
                match api::qr_check(&key).await {
                    Ok(v) => {
                        if !live!() {
                            break;
                        }
                        let code = api::code_of(&v);
                        match code {
                            800 => {
                                set_info("二维码已失效，请重新扫码".to_string());
                                key = fetch_qr().await.unwrap_or_default();
                            }
                            802 => set_info("扫描成功，请在手机上确认登录".to_string()),
                            801 => set_info("打开网易云音乐APP扫码登录".to_string()),
                            803 => {
                                api::sync_cookies_from_body(&v);
                                set_info("登录成功，请稍等...".to_string());
                                ctx.account_ready.set(false);
                                let success = api::LoginSuccess {
                                    profile: api::profile_from_account_body(&v),
                                };
                                let ctx2 = ctx.clone();
                                spawn_local(async move {
                                    if ctx2.finish_login(success).await.is_ok() {
                                        ctx2.toast("登录成功");
                                        navigate("/library", Default::default());
                                    } else {
                                        // Keep the session cookies; a later
                                        // `/user/account` refresh decides.
                                        ctx2.account_ready.set(true);
                                        ctx2.refresh_account();
                                        ctx2.toast("登录状态获取失败，请刷新页面重试");
                                    }
                                });
                                break;
                            }
                            _ => {}
                        }
                    }
                    Err(e) => set_info(format!("检查登录状态失败：{e}")),
                }
            }
        });
    }

    let do_phone_login = {
        let ctx = ctx.clone();
        let navigate = navigate.clone();
        move || {
            if processing.get_untracked() {
                return;
            }
            let cc = country_code.get_untracked();
            let ph = phone.get_untracked();
            let pw = password.get_untracked();
            if cc.trim().is_empty() || ph.trim().is_empty() || pw.is_empty() {
                native_alert("国家区号或手机号不正确");
                return;
            }
            processing.set(true);
            let ctx2 = ctx.clone();
            let navigate = navigate.clone();
            spawn_local(async move {
                let cc_clean = cc.replace('+', "").replace(' ', "");
                let ph_clean = ph.replace(' ', "");
                match api::login_cellphone(&ph_clean, &pw, &cc_clean).await {
                    Ok(success) => match ctx2.finish_login(success).await {
                        Ok(()) => {
                            processing.set(false);
                            ctx2.toast("登录成功");
                            navigate("/library", Default::default());
                        }
                        Err(e) => {
                            processing.set(false);
                            ctx2.toast(format!("登录失败：{e}"));
                        }
                    },
                    Err(e) => {
                        processing.set(false);
                        native_alert(&format!("发生错误，请检查你的账号密码是否正确\n{e}"));
                    }
                }
            });
        }
    };

    let do_email_login = {
        let ctx = ctx.clone();
        let navigate = navigate.clone();
        move || {
            if processing.get_untracked() {
                return;
            }
            let em = email.get_untracked();
            let pw = password.get_untracked();
            if em.trim().is_empty() || pw.is_empty() || !valid_email(em.trim()) {
                native_alert("邮箱不正确");
                return;
            }
            processing.set(true);
            let ctx2 = ctx.clone();
            let navigate = navigate.clone();
            spawn_local(async move {
                let em_clean = em.replace(' ', "");
                match api::login_email(&em_clean, &pw).await {
                    Ok(success) => match ctx2.finish_login(success).await {
                        Ok(()) => {
                            processing.set(false);
                            ctx2.toast("登录成功");
                            navigate("/library", Default::default());
                        }
                        Err(e) => {
                            processing.set(false);
                            ctx2.toast(format!("登录失败：{e}"));
                        }
                    },
                    Err(e) => {
                        processing.set(false);
                        native_alert(&format!("发生错误，请检查你的账号密码是否正确\n{e}"));
                    }
                }
            });
        }
    };

    let phone_login_sv = StoredValue::new(do_phone_login);
    let email_login_sv = StoredValue::new(do_email_login);
    let do_login = move || match mode.get_untracked().as_str() {
        "phone" => phone_login_sv.with_value(|f| f()),
        "email" => email_login_sv.with_value(|f| f()),
        _ => {}
    };
    let do_login_sv = StoredValue::new(do_login);

    view! {
        <div class="login">
            <div class="login-container">
                <div class="section-1">
                    <img src="/img/logos/netease-music.png" alt="" />
                </div>
                <div class="title">"登录网易云账号"</div>
                <div class="section-2">
                    <Show when=move || mode.get() == "phone">
                        <div class="input-box">
                            <div class="container" class:active=move || {
                                let f = input_focus.get();
                                f == "phone" || f == "countryCode"
                            }>
                                <Icon name="mobile" />
                                <div class="inputs">
                                    <input
                                        id="countryCode"
                                        placeholder=move || if input_focus.get() == "countryCode" { "" } else { "国际区号" }
                                        prop:value=country_code
                                        on:input=move |ev| country_code.set(event_target_value(&ev))
                                        on:focus=move |_| input_focus.set("countryCode".to_string())
                                        on:blur=move |_| input_focus.set(String::new())
                                    />
                                    <input
                                        id="phoneNumber"
                                        placeholder=move || if input_focus.get() == "phone" { "" } else { "手机号" }
                                        prop:value=phone
                                        on:input=move |ev| phone.set(event_target_value(&ev))
                                        on:focus=move |_| input_focus.set("phone".to_string())
                                        on:blur=move |_| input_focus.set(String::new())
                                    />
                                </div>
                            </div>
                        </div>
                    </Show>
                    <Show when=move || mode.get() == "email">
                        <div class="input-box">
                            <div class="container" class:active=move || input_focus.get() == "email">
                                <Icon name="mail" />
                                <div class="inputs">
                                    <input
                                        id="email"
                                        type="email"
                                        placeholder=move || if input_focus.get() == "email" { "" } else { "邮箱" }
                                        prop:value=email
                                        on:input=move |ev| email.set(event_target_value(&ev))
                                        on:focus=move |_| input_focus.set("email".to_string())
                                        on:blur=move |_| input_focus.set(String::new())
                                    />
                                </div>
                            </div>
                        </div>
                    </Show>
                    <Show when=move || mode.get() != "qrCode">
                        <div class="input-box">
                            <div class="container" class:active=move || input_focus.get() == "password">
                                <Icon name="lock" />
                                <div class="inputs">
                                    <input
                                        id="password"
                                        type="password"
                                        placeholder=move || if input_focus.get() == "password" { "" } else { "密码" }
                                        prop:value=password
                                        on:input=move |ev| password.set(event_target_value(&ev))
                                        on:focus=move |_| input_focus.set("password".to_string())
                                        on:blur=move |_| input_focus.set(String::new())
                                        on:keydown=move |ev: web_sys::KeyboardEvent| {
                                            if ev.key() == "Enter" {
                                                do_login_sv.with_value(|f| f());
                                            }
                                        }
                                    />
                                </div>
                            </div>
                        </div>
                    </Show>
                    <Show when=move || mode.get() == "qrCode">
                        <div>
                            <Show when=move || !qr_image.with(|s| s.is_empty())>
                                <div class="qr-code-container">
                                    <img src=move || qr_image.get() loading="lazy" alt="登录二维码" />
                                </div>
                            </Show>
                            <div class="qr-code-info">{move || qr_info.get()}</div>
                        </div>
                    </Show>
                </div>
                <Show when=move || mode.get() != "qrCode">
                    <div class="confirm">
                        <Show
                            when=move || !processing.get()
                            fallback=|| view! {
                                <button class="loading" disabled=true>
                                    <span></span><span></span><span></span>
                                </button>
                            }
                        >
                            <button on:click=move |_| {
                                if mode.get_untracked() == "phone" {
                                    phone_login_sv.with_value(|f| f());
                                } else {
                                    email_login_sv.with_value(|f| f());
                                }
                            }>"登录"</button>
                        </Show>
                    </div>
                </Show>
                <div class="other-login">
                    <Show when=move || mode.get() != "email">
                        <a on:click=move |_| mode.set("email".to_string())>"邮箱登录"</a>
                    </Show>
                    <Show when=move || mode.get() == "qrCode">
                        <span>"|"</span>
                    </Show>
                    <Show when=move || mode.get() != "phone">
                        <a on:click=move |_| mode.set("phone".to_string())>"手机号登录"</a>
                    </Show>
                    <Show when=move || mode.get() != "qrCode">
                        <span>"|"</span>
                    </Show>
                    <Show when=move || mode.get() != "qrCode">
                        <a on:click=move |_| mode.set("qrCode".to_string())>"二维码登录"</a>
                    </Show>
                </div>
                <Show when=move || mode.get() != "qrCode">
                    <div class="notice">
                        "YesPlayMusic 承诺不会保存你的任何账号信息到云端。"<br />
                        "你的密码会在本地进行 MD5 加密后再传输到网易云 API。"<br />
                        "YesPlayMusic 并非网易云官方网站，输入账号信息前请慎重考虑。 你也可以前往 "
                        <a href="https://github.com/qier222/YesPlayMusic" target="_blank" rel="noreferrer">
                            "YesPlayMusic 的 GitHub 源代码仓库"
                        </a>
                        " 自行构建并使用自托管的网易云 API。"
                    </div>
                </Show>
            </div>
        </div>
    }
}

#[component]
pub fn LoginUsernamePage() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let navigate = use_navigate();
    let keyword = RwSignal::new(String::new());
    let results = RwSignal::new(Vec::<UserProfile>::new());
    let active = RwSignal::new(None::<UserProfile>);
    let ctx_search = ctx.clone();
    let do_search = move || {
        let kw = keyword.get_untracked();
        if kw.trim().is_empty() {
            return;
        }
        let ctx2 = ctx_search.clone();
        spawn_local(async move {
            match api::search_users(kw.trim(), 9).await {
                Ok(list) => {
                    active.set(list.first().cloned());
                    results.set(list);
                }
                Err(e) => ctx2.toast(format!("搜索失败：{e}")),
            }
        });
    };
    let do_search_enter = do_search.clone();
    let confirm = {
        let ctx = ctx.clone();
        let navigate = navigate.clone();
        move |_| {
            let Some(profile) = active.get_untracked() else {
                return;
            };
            let uid = profile.user_id;
            ctx.enter_username_mode(profile);
            let ctx2 = ctx.clone();
            let navigate = navigate.clone();
            spawn_local(async move {
                if let Ok(list) = api::fetch_user_playlists(uid).await {
                    if let Some(first) = list.first() {
                        let liked_id = first.id;
                        ctx2.liked.update(|l| {
                            l.liked_playlist_id = liked_id;
                            l.playlists = list;
                        });
                        ctx2.persist_data();
                    }
                }
                navigate("/library", Default::default());
            });
        }
    };

    view! {
        <div class="login username-login">
            <div>
                <div class="title">"用户名登录"</div>
                <div class="section">
                    <div class="search-box">
                        <div class="container">
                            <Icon name="search" />
                            <div class="input">
                                <input
                                    placeholder="请输入你的网易云用户名"
                                    prop:value=keyword
                                    on:input=move |ev| keyword.set(event_target_value(&ev))
                                    on:keydown=move |ev: web_sys::KeyboardEvent| {
                                        if ev.key() == "Enter" {
                                            do_search_enter();
                                        }
                                    }
                                />
                            </div>
                        </div>
                    </div>
                </div>
                <div class="sestion">
                    <div class="name">
                        {move || if active.with(|a| a.is_some()) {
                            "在列表中选中你的账号"
                        } else {
                            "按 Enter 搜索"
                        }}
                    </div>
                    <div class="user-list">
                        {move || results.get().into_iter().map(|user| {
                            let id = user.user_id;
                            let nickname = user.nickname.clone();
                            let avatar = user.avatar(512);
                            let is_active = active.with(|a| a.as_ref().map(|u| u.user_id) == Some(id));
                            let user_for_click = user.clone();
                            view! {
                                <div
                                    class="user"
                                    class:active=is_active
                                    on:click=move |_| active.set(Some(user_for_click.clone()))
                                >
                                    <img class="head" src=avatar loading="lazy" alt="" />
                                    <div class="nickname">{nickname}</div>
                                </div>
                            }
                        }).collect_view()}
                    </div>
                </div>
                <Show when=move || active.with(|a| a.is_some())>
                    <button class="button-two-tone blue" on:click=confirm.clone()>"确认"</button>
                </Show>
            </div>
        </div>
    }
}

#[component]
pub fn LastfmCallbackPage() -> impl IntoView {
    let message = RwSignal::new("连接失败，请重试或联系开发者（无Token）".to_string());
    let done = RwSignal::new(true);
    if let Some(window) = web_sys::window() {
        if let Ok(search) = window.location().search() {
            let trimmed = search.trim_start_matches('?');
            let token = trimmed
                .split('&')
                .find_map(|pair| pair.strip_prefix("token="))
                .unwrap_or("");
            if !token.is_empty() {
                message.set("Last.fm 连接功能需要配置 API Key".to_string());
                done.set(true);
            }
        }
    }
    view! {
        <div class="lastfm-callback">
            <div class="section-1">
                <img src="/img/logos/yesplaymusic.png" alt="" />
                <Icon name="x" />
                <img src="/img/logos/lastfm.png" alt="" />
            </div>
            <div class="message">{move || message.get()}</div>
            <Show when=move || done.get()>
                <button on:click=move |_| {
                    let _ = js_sys::eval("window.close()");
                }>"完成"</button>
            </Show>
        </div>
    }
}
