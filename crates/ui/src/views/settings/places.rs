//! Everything in the settings that goes by a name, so that it can be found by it.

use gpui_kit::*;
use mia_domain::{CustomDuty, Duty, Profile, TeamSettings};
use mia_models::{Helper, Settings};

use super::{Part, limits::Bound, notices::Call};
use crate::{
    Language,
    window::{desk::Spot, keys::Shortcut, search::fit, words::joined},
};

/// Something the user can set.
pub struct Setting {
    pub spot: Spot,
    pub name: SharedString,
    /// Where it is.
    pub about: SharedString,
    /// Words that lead to it without being shown, in both languages.
    pub also: &'static str,
}

/// All settings, from the first part to the last.
pub fn all(
    models: &Settings,
    agents: &[Profile],
    teams: &TeamSettings,
    own_duties: &[CustomDuty],
    l: Language,
) -> Vec<Setting> {
    let settings = l.settings();
    let mut all = Vec::new();
    for part in Part::GROUPS.iter().copied().flatten().copied() {
        let within = SharedString::from(joined([settings, l.part(part)]));
        let setting = |spot, name: &str, about, also| Setting {
            spot,
            name: name.to_owned().into(),
            about,
            also,
        };
        all.push(setting(
            part.spot(),
            l.part(part),
            settings.into(),
            part.also(),
        ));
        match part {
            Part::Look => {
                for (name, also) in [
                    (
                        l.theme(),
                        "theme appearance dark light colour color 主题 外观 深色 浅色 颜色",
                    ),
                    (l.language(), "language english chinese 语言 英文 中文 简体"),
                    (
                        l.size_of_mia(),
                        "size zoom scale larger smaller percent 大小 放大 缩小 缩放",
                    ),
                    (
                        l.terminal_letters(),
                        "terminal font size letters 终端 字号 字体 大小",
                    ),
                ] {
                    all.push(setting(Spot::Look, name, within.clone(), also));
                }
            }
            Part::You => {
                for (name, also) in [
                    (l.your_name(), "your name me 你的名字 称呼"),
                    (l.your_picture(), "picture photo avatar me 头像 图片 照片"),
                    (
                        l.your_data(),
                        "data folder files backup path 数据 文件夹 目录 备份",
                    ),
                ] {
                    all.push(setting(Spot::You, name, within.clone(), also));
                }
            }
            Part::Program => {
                for (name, also) in [
                    (
                        l.when_you_log_in(),
                        "start login autostart background service 登录 启动 自启 后台 服务",
                    ),
                    (l.version(), "about version number 关于 版本 版本号"),
                    (
                        l.made_with(),
                        "licence license open source fonts 许可证 开源 字体",
                    ),
                ] {
                    all.push(setting(Spot::Program, name, within.clone(), also));
                }
            }
            Part::Notices => all.extend(Call::ALL.map(|call| {
                let also = "notification notices desktop alert 通知 提醒 桌面";
                setting(Spot::Notices, l.call(call).0, within.clone(), also)
            })),
            Part::Keys => {
                let also = "keys shortcut keyboard 快捷键 按键 键盘";
                let names = Shortcut::ALL.map(|shortcut| l.shortcut(shortcut));
                all.extend(
                    names
                        .into_iter()
                        .chain([l.short_keys_in_terminal()])
                        .map(|name| setting(Spot::Keys, name, within.clone(), also)),
                );
            }
            Part::Devices => {
                for (name, also) in [
                    (
                        l.allow_paired_devices(),
                        "remote other computer device allow switch 远程 其他电脑 设备 允许",
                    ),
                    (
                        l.pair_a_device(),
                        "pair pairing code connect device 配对 配对码 连接 设备",
                    ),
                    (
                        l.encryption_on_the_line(),
                        "tls certificate tunnel 证书 加密 隧道",
                    ),
                    (
                        l.paired_devices(),
                        "devices turn away revoke 已配对 设备 撤回",
                    ),
                ] {
                    all.push(setting(Spot::Devices, name, within.clone(), also));
                }
            }
            Part::Agents => {
                for (name, also) in [
                    (l.default_agent(), "default agent first 默认"),
                    (
                        l.chat_or_terminal(),
                        "mode shown chat terminal 模式 显示 聊天 终端",
                    ),
                ] {
                    all.push(setting(Spot::Agents, name, within.clone(), also));
                }
                all.push(setting(
                    Spot::NewAgent,
                    l.add_an_agent(),
                    within.clone(),
                    "add new custom agent command acp 添加 自定义 命令",
                ));
                all.extend(agents.iter().map(|agent| {
                    setting(
                        Spot::Agent(agent.id.clone()),
                        &agent.name,
                        within.clone(),
                        "agent program path environment variable model permission install 路径 \
                         环境变量 模型 权限 安装",
                    )
                }));
            }
            Part::Teams => {
                let also = "team duty mission member model effort 团队 职责 任务 成员 模型 强度";
                let names = teams.teams.iter().map(|team| team.name.clone().into());
                let duties = Duty::OWN.iter().map(|duty| l.duty(duty, &[]));
                // Their table is not there without a team.
                let duties = duties.filter(|_| !teams.teams.is_empty());
                let all_of_them = names.chain(duties).map(|name| (Spot::Teams, name));
                let own = own_duties.iter();
                let own = own.map(|duty| (Spot::Duty(duty.id), duty.name.clone().into()));
                let new = (Spot::NewDuty, l.add_a_duty().into());
                let places = all_of_them.chain(own).chain([new]);
                all.extend(places.map(|(spot, name): (Spot, SharedString)| {
                    setting(spot, &name, within.clone(), also)
                }));
            }
            Part::Browser => {
                for (name, also) in [
                    (
                        l.browser_in_use(),
                        "browser chrome chromium program path download install 浏览器 程序 路径 \
                         下载 安装",
                    ),
                    (
                        l.browser_mirror(),
                        "mirror download address chrome 镜像 下载 地址",
                    ),
                    (
                        l.lasting_logins(),
                        "logins profile cookies signed in account project 登录 账号 项目 资料",
                    ),
                ] {
                    all.push(setting(Spot::Browser, name, within.clone(), also));
                }
            }
            Part::Providers => {
                all.push(setting(
                    Spot::NewProvider,
                    l.add_a_provider(),
                    within.clone(),
                    "add new provider api 添加 新建 服务商",
                ));
                all.extend(models.providers.iter().map(|provider| {
                    let about = joined([&*within, &provider.base_url]).into();
                    let spot = Spot::Provider(provider.id);
                    setting(
                        spot,
                        &provider.name,
                        about,
                        "provider key address 服务商 密钥 地址",
                    )
                }));
            }
            Part::Models => {
                for provider in &models.providers {
                    let within = joined([&*within, &provider.name]);
                    all.extend(provider.models.iter().enumerate().map(|(nth, model)| {
                        let about = joined([&*within, &model.id]).into();
                        setting(
                            Spot::Model(provider.id, nth),
                            &model.name,
                            about,
                            "model 模型",
                        )
                    }));
                }
            }
            Part::Helpers => all.extend(Helper::ALL.map(|helper| {
                setting(
                    Spot::Helpers,
                    l.helper(helper).0,
                    within.clone(),
                    match helper {
                        Helper::Title => "title name session 标题 名字 会话",
                        Helper::CommitMessage => "commit message git 提交 说明",
                        Helper::PullRequest => "pull request pr 拉取请求 合并请求",
                        Helper::RunSummary => "summary run automation 摘要 运行 自动化",
                    },
                )
            })),
            Part::Limits => {
                let also = "limit most at once chain loop mission tokens 上限 最多 循环 任务 用量";
                let bounds = Bound::ALL.into_iter();
                let bounds = bounds.filter(|bound| *bound != Bound::PairMinutes);
                let names = bounds.map(|bound| l.bound(bound).0);
                all.extend(
                    names
                        .chain([l.tokens_per_day()])
                        .chain(l.mission_bounds())
                        .map(|name| setting(Spot::Limits, name, within.clone(), also)),
                );
            }
        }
    }
    all
}

/// The settings that fit what the user has typed, best first.
pub fn search(query: &str, all: Vec<Setting>) -> Vec<Setting> {
    let rank = |setting: Setting| {
        let about = format!("{} {}", setting.about, setting.also);
        Some((fit(query, &setting.name, &about)?, setting))
    };
    let mut found: Vec<_> = all.into_iter().filter_map(rank).collect();
    // Those that fit equally well stay in order.
    found.sort_by_key(|(fit, _)| std::cmp::Reverse(*fit));
    found.into_iter().map(|(_, setting)| setting).collect()
}

impl Part {
    fn also(self) -> &'static str {
        match self {
            Self::You => "you user me general 你 用户 我 通用",
            Self::Look => "appearance theme general 样子 主题 通用",
            Self::Notices => "notices alert desktop 提醒 桌面",
            Self::Keys => "keyboard terminal 键盘 按键 终端",
            Self::Devices => {
                "other computers remote device pair tls tunnel 其他电脑 远程 设备 配对 证书 隧道"
            }
            Self::Program => "start background about version 启动 后台 关于 版本",
            Self::Agents => "agent cli install mode permission environment 安装 模式 权限 环境变量",
            Self::Teams => "team duty mission agent model effort 团队 职责 任务 模型 思考 强度",
            Self::Browser => "browser chrome chromium web pages 浏览器 网页",
            Self::Providers => {
                "api key keyring address header proxy timeout retry 密钥 密钥环 地址 请求头 代理 \
                 超时 重试"
            }
            Self::Models => "model context limit option effort 上下文 上限 选项 思考 强度",
            Self::Helpers => "helper assistant write small text 助手 代写 文字",
            Self::Limits => "limit safety loop 上限 限制 安全 循环",
        }
    }
}
