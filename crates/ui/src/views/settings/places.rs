//! Everything in the settings that goes by a name, so that it can be found by it.

use gpui_kit::*;
use mia_domain::Profile;
use mia_models::{Helper, Settings};

use super::{Part, limits::Bound};
use crate::{
    Language,
    window::{desk::Spot, search::fit, words::joined},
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
pub fn all(models: &Settings, agents: &[Profile], l: Language) -> Vec<Setting> {
    let settings = l.pick("Settings", "设置");
    let mut all = Vec::new();
    for part in Part::ALL {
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
            Part::General => {
                for (name, also) in [
                    (
                        l.pick("Theme", "主题"),
                        "theme appearance dark light colour color 主题 外观 深色 浅色 颜色",
                    ),
                    (
                        l.pick("Language", "语言"),
                        "language english chinese 语言 英文 中文 简体",
                    ),
                    (
                        l.pick("Size of letters in a terminal", "终端里的字号"),
                        "terminal font size letters 终端 字号 字体 大小",
                    ),
                    (
                        l.pick("Shortcuts in a terminal", "终端里的快捷键"),
                        "terminal keys shortcuts keyboard 终端 快捷键 按键 键盘",
                    ),
                    (
                        l.pick("Your data", "你的数据"),
                        "data folder files backup path 数据 文件夹 目录 备份",
                    ),
                ] {
                    all.push(setting(Spot::General, name, within.clone(), also));
                }
            }
            Part::Agents => {
                for (name, also) in [
                    (
                        l.pick("Default agent", "默认 agent"),
                        "default agent first 默认",
                    ),
                    (
                        l.pick("Chat or Terminal", "聊天或终端"),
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
                let also = "limit most at once chain loop tokens 上限 最多 循环 用量";
                let bounds = Bound::ALL.into_iter();
                let bounds = bounds.filter(|bound| *bound != Bound::PairMinutes);
                let names = bounds.map(|bound| l.bound(bound).0);
                all.extend(
                    names
                        .chain([l.tokens_per_day()])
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
            Self::General => "general look 通用 外观",
            Self::Agents => "agent cli install mode permission environment 安装 模式 权限 环境变量",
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
