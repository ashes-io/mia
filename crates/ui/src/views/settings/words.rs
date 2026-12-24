//! What is wrong with a value, in both languages.

use gpui_kit::SharedString;
use mia_domain::OptionError;
use mia_models::{CallError, Field};

use crate::Language;

/// Why a value has no effect.
#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    Missing,
    /// It is no whole number between these two.
    NotWhole {
        min: u32,
        max: u32,
    },
    /// Something else has this name.
    Taken,
    NotANumber,
    /// It has to be more than this.
    NotAbove(f64),
    /// It is no number of tokens.
    NotTokens,
    NotJson {
        line: usize,
        column: usize,
    },
    /// The piece of JSON is not in braces.
    NoObject,
    /// The piece of JSON does not say where the value goes.
    NoPlace,
    /// The path does not begin at the top.
    NoFullPath,
    /// No environment variable can have this name.
    NoVariable,
    /// It is no address that begins with https://.
    NotSecure,
    Call(CallError),
}

/// The whole number that `text` stands for.
pub fn whole(text: &str, min: u32, max: u32) -> Result<u32, Problem> {
    let number = text.parse().ok();
    number
        .filter(|number| (min..=max).contains(number))
        .ok_or(Problem::NotWhole { min, max })
}

/// A number of tokens as people write it, such as 200000, 200K or 1M. Nothing means that it is
/// unknown.
pub fn read_tokens(text: &str) -> Result<Option<u64>, Problem> {
    let plain = text.replace([',', '_', ' '], "").to_lowercase();
    if plain.is_empty() {
        return Ok(None);
    }
    let (number, unit) = match plain.strip_suffix('k') {
        Some(number) => (number, 1e3),
        None => match plain.strip_suffix('m') {
            Some(number) => (number, 1e6),
            None => (&*plain, 1.),
        },
    };
    let tokens = number.parse().map(|number: f64| number * unit);
    let tokens = tokens
        .ok()
        .filter(|it| (1. ..1e15).contains(it) && it.fract() == 0.);
    tokens.map(|it| Some(it as u64)).ok_or(Problem::NotTokens)
}

impl Language {
    pub fn complaint(self, problem: &Problem) -> SharedString {
        match problem {
            Problem::Missing => self.pick("Fill this in.", "这里不能空着。").into(),
            Problem::NotWhole { min, max } => match self {
                Self::English => format!("This must be a whole number from {min} to {max}."),
                Self::Chinese => format!("请填 {min} 到 {max} 之间的整数。"),
            }
            .into(),
            Problem::Taken => self
                .pick("Something else has this name.", "这个名字已经用过了。")
                .into(),
            Problem::NoFullPath => self
                .pick(
                    "Write the whole path, beginning with /.",
                    "请写完整的路径，以 / 开头。",
                )
                .into(),
            Problem::NoVariable => self
                .pick(
                    "Use letters, digits and _, and no digit first.",
                    "只能用字母、数字和 _，而且不能以数字开头。",
                )
                .into(),
            Problem::NotSecure => self
                .pick(
                    "Write an address that begins with https://. What comes from there is run as \
                     a program.",
                    "请填以 https:// 开头的地址：从那里下载的东西会作为程序运行。",
                )
                .into(),
            Problem::NotANumber => self.pick("This must be a number.", "请填一个数字。").into(),
            Problem::NotAbove(least) => match self {
                Self::English => format!("This must be more than {least}."),
                Self::Chinese => format!("这个数要大于 {least}。"),
            }
            .into(),
            Problem::NotTokens => self
                .pick(
                    "Write a number of tokens, such as 200000 or 200K.",
                    "请填 token 数，比如 200000 或 200K。",
                )
                .into(),
            Problem::NotJson { line, column } => match self {
                Self::English => {
                    format!("This is no JSON yet: look at line {line}, character {column}.")
                }
                Self::Chinese => format!("这还不是 JSON：请看第 {line} 行第 {column} 个字符。"),
            }
            .into(),
            Problem::NoObject => self
                .pick(
                    "The piece must be an object, in braces.",
                    "这一段要是一个对象，写在大括号里。",
                )
                .into(),
            Problem::NoPlace => self
                .pick(
                    "Write \"{value}\" where the value goes.",
                    "请在放这个值的位置写 \"{value}\"。",
                )
                .into(),
            Problem::Call(error) => self.call_error(error),
        }
    }

    /// Why a call fails and, where it is not plain from that, what to do.
    pub fn call_error(self, error: &CallError) -> SharedString {
        match self {
            Self::English => match error {
                CallError::MissingVariable(_) => sentence(&format!(
                    "{error}, at least not for mia. If you have just set it, start mia again; one \
                     that only a shell sets is missing when mia is started from the desktop"
                )),
                error => sentence(&error.to_string()),
            },
            Self::Chinese => chinese(error).into(),
        }
    }
}

/// The words as a sentence of their own.
fn sentence(words: &str) -> SharedString {
    let mut letters = words.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    let mut sentence: String = first.chain(letters).collect();
    if !sentence.ends_with(['.', '!', '?', '…', '。', '！', '？']) {
        sentence.push('.');
    }
    sentence.into()
}

fn chinese(error: &CallError) -> String {
    match error {
        CallError::InvalidAddress => {
            "地址要以 http:// 或 https:// 开头，写明服务器，并且不带查询参数。".into()
        }
        CallError::InvalidProxy => {
            "代理要写成 http://host:port 或 socks5://host:port 的样子。".into()
        }
        CallError::InvalidHeader(name) => format!("请求头 {name} 的名称或内容无法发送。"),
        CallError::Exposed(Field::Header(name)) => {
            format!("请求头 {name} 会以明文保存。请在密钥的位置写 {{key}}。")
        }
        CallError::Exposed(Field::Proxy) => {
            "代理地址里的密码会以明文保存。请改用环境变量 HTTPS_PROXY。".into()
        }
        CallError::Exposed(_) => "地址里的密码会以明文保存。请改用密钥。".into(),
        CallError::Undeliverable(option) => {
            format!("选项 {option} 没有说明它的值放在请求的什么位置。")
        }
        CallError::InvalidOption { option, error } => {
            format!("选项 {option} 不能取这个值：{}。", option_error(error))
        }
        CallError::MissingVariable(name) => format!(
            "mia 看不到环境变量 {name}。如果刚刚才设置，请重启 mia；只在 shell 里设置的变量，\
             从桌面启动的 mia 是看不到的。"
        ),
        CallError::MissingKey => "密钥环里没有这个地址的密钥。".into(),
        CallError::InvalidKey => "密钥里有无法发送的字符。".into(),
        CallError::Keyring(reason) => format!("系统密钥环无法使用：{reason}"),
        CallError::Unreachable { host, reason } => format!("连不上 {host}：{reason}"),
        CallError::ProxyFailed { proxy, reason } => format!("代理 {proxy} 没有连通：{reason}"),
        CallError::TimedOut { seconds } => format!("等了 {seconds} 秒没有收到回答。"),
        CallError::Broken(reason) => format!("回答还没收完，连接就断了：{reason}"),
        CallError::Moved(place) => format!("服务器说它的地址已经改为 {place}"),
        CallError::WrongAddress { url, message } => format!("{url} 没有对应的服务：{message}"),
        CallError::WrongProtocol => "服务器的回答不符合所选的协议。".into(),
        CallError::KeyRefused(message) => format!("密钥被拒绝：{message}"),
        CallError::NoSuchModel(message) => format!("服务商没有这个模型：{message}"),
        CallError::Refused {
            status, message, ..
        } => format!("服务商拒绝了请求（状态码 {status}）：{message}"),
        CallError::RateLimited { message, .. } => format!("请求太频繁：{message}"),
        CallError::ServerFailed { status, message } => {
            format!("服务商那边出了问题（状态码 {status}）：{message}")
        }
        CallError::OutputLimit => "回答达到输出上限，被截断了。".into(),
        CallError::NoText(reason) => format!("模型没有给出回答（{reason}）。"),
        CallError::Cancelled => "已取消。".into(),
    }
}

fn option_error(error: &OptionError) -> String {
    match error {
        OptionError::NoSuchOption => "模型没有这个选项".into(),
        OptionError::WrongType => "类型不对".into(),
        OptionError::NotAChoice => "不在可选的值里".into(),
        OptionError::OutOfRange { min, max } => format!("要在 {min} 到 {max} 之间"),
        OptionError::OffStep { min, step } => format!("要从 {min} 开始，每次增加 {step}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_read_as_people_write_them() {
        for (text, tokens) in [
            ("200000", Some(200_000)),
            ("200,000", Some(200_000)),
            ("200K", Some(200_000)),
            ("1.5 m", Some(1_500_000)),
            ("", None),
        ] {
            assert_eq!(read_tokens(text), Ok(tokens), "{text}");
        }
        for text in ["0", "-1", "1.5", "many", "k", "inf", "nan"] {
            assert_eq!(read_tokens(text), Err(Problem::NotTokens), "{text}");
        }
    }
}
