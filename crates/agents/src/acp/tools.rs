//! What an agent does with its tools, in mia's words.

use mia_domain::{Approval, ChangeKind, Effect, FileChange, Hunk, ToolCall, ToolEnd, ToolKind};

use super::wire::{Block, Kind, PermissionKind, PermissionOption, Status, Tool, ToolContent};
use crate::describe;

pub fn call(tool: &Tool) -> ToolCall {
    let title = tool.title.as_ref().or(tool.name.as_ref());
    ToolCall {
        id: tool.tool_call_id.clone(),
        kind: match tool.kind.unwrap_or(Kind::Other) {
            Kind::Read => ToolKind::Read,
            Kind::Edit | Kind::Delete | Kind::Move => ToolKind::Edit,
            Kind::Search => ToolKind::Search,
            Kind::Execute => ToolKind::Run,
            Kind::Fetch => ToolKind::Fetch,
            Kind::Mia => ToolKind::Mia,
            Kind::Other => ToolKind::Other,
        },
        title: title.cloned().unwrap_or_default(),
        input: match &tool.raw_input {
            Some(input) if !input.is_null() => describe::input(input),
            _ => String::new(),
        },
        changes: contents(tool)
            .filter_map(|content| change(tool, content))
            .collect(),
    }
}

/// What the tool has given back, in the form in which the user is to see it. `end` is `None` as
/// long as it runs.
pub fn output(tool: &Tool, call: &ToolCall, end: Option<ToolEnd>) -> String {
    match end {
        // All there is then is an instruction to the model.
        Some(ToolEnd::Denied) => return String::new(),
        Some(ToolEnd::Succeeded) if !call.changes.is_empty() => return String::new(),
        _ => {}
    }
    let texts = contents(tool).filter_map(|content| match content {
        ToolContent::Content {
            content: Block::Text { text },
        } => Some(&**text),
        _ => None,
    });
    let texts = texts.collect::<Vec<_>>().join("\n");
    let output = match &tool.raw_output {
        Some(output) if texts.is_empty() && !output.is_null() => describe::input(output),
        _ => texts,
    };
    // Commands that believe to be on a terminal end their lines like this.
    output.replace("\r\n", "\n").trim_end().into()
}

fn contents(tool: &Tool) -> impl Iterator<Item = &ToolContent> {
    tool.content.iter().flatten()
}

fn change(tool: &Tool, content: &ToolContent) -> Option<FileChange> {
    let ToolContent::Diff {
        path,
        old_text,
        new_text,
    } = content
    else {
        return None;
    };
    let mut hunks = match old_text {
        Some(before) => Hunk::between(before, new_text),
        None => vec![describe::all_new(new_text)],
    };
    if tool.status != Some(Status::Completed) {
        // The plan may show only a part of the file, and then nobody knows where that is.
        hunks.iter_mut().for_each(|hunk| hunk.start = None);
    }
    Some(FileChange {
        path: path.clone(),
        kind: match (tool.kind, old_text) {
            (Some(Kind::Delete), _) => ChangeKind::Deleted,
            (_, Some(_)) => ChangeKind::Edited,
            (_, None) => ChangeKind::Created,
        },
        hunks,
    })
}

/// The answer that allows a call, and as little beyond it as possible.
pub fn allowance(options: &[PermissionOption]) -> Option<&str> {
    [PermissionKind::AllowOnce, PermissionKind::AllowAlways]
        .into_iter()
        .find_map(|kind| options.iter().find(|option| option.kind == kind))
        .map(|option| &*option.option_id)
}

pub fn approvals(options: &[PermissionOption]) -> Vec<Approval> {
    let approval = |option: &PermissionOption| {
        let mut same = options.iter().filter(|it| it.kind == option.kind);
        let is_plain = same.nth(1).is_none()
            && matches!(
                option.kind,
                PermissionKind::AllowOnce | PermissionKind::RejectOnce
            );
        Approval {
            id: option.option_id.clone(),
            effect: option.effect(),
            scope: (!is_plain).then(|| option.name.clone()),
        }
    };
    options.iter().map(approval).collect()
}

impl PermissionOption {
    pub fn effect(&self) -> Effect {
        match self.kind {
            PermissionKind::AllowOnce => Effect::AllowOnce,
            PermissionKind::AllowAlways => Effect::AllowForSession,
            PermissionKind::RejectOnce | PermissionKind::RejectAlways => Effect::Deny,
        }
    }
}
