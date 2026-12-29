use std::{cell::RefCell, collections::HashMap, sync::LazyLock};

use serde_json::{Map, Value as Json, json};
use starlark::{
    codemap::FileSpan,
    environment::{Globals, GlobalsBuilder, LibraryExtension, Module},
    eval::Evaluator,
    starlark_module,
    syntax::{AstModule, Dialect, DialectTypes},
    values::{
        Value,
        dict::UnpackDictEntries,
        none::{NoneOr, NoneType},
        tuple::UnpackTuple,
    },
};

use crate::{
    Answers, Input, Limits, Next, Progress, ScriptCall, ScriptError, ScriptFault, ScriptJob,
    ScriptLine, ScriptPosition, form::form,
};

/// Python as far as models write it out of habit. A script is one file and cannot load others.
const DIALECT: Dialect = Dialect {
    enable_load: false,
    enable_types: DialectTypes::ParseOnly,
    enable_f_strings: true,
    ..Dialect::Extended
};

/// How many bytes the values of a script may take.
const MEMORY: usize = 256 << 20;

static GLOBALS: LazyLock<Globals> = LazyLock::new(|| {
    use LibraryExtension::{Filter, Json, Map, SetType};
    GlobalsBuilder::extended_by(&[Filter, Json, Map, SetType])
        .with(building_blocks)
        .build()
});

/// Runs a script from the top with the results that there are, until it needs others.
///
/// The limits stop a script that does too much by mistake. One that is made for it can still use up
/// the memory of the process or its stack, which ends the process.
pub fn run(input: &Input) -> Result<Progress, ScriptError> {
    let limits = input.limits;
    let script = AstModule::parse("workflow", input.script.clone(), &DIALECT)
        .map_err(|error| told(&error))?;
    RUN.set(Run::new(input.answers.clone(), limits));
    let (ended, steps) = Module::with_temp_heap(|module| {
        module.set("args", module.heap().alloc(&input.args));
        let mut eval = Evaluator::new(&module);
        let limited = eval
            .set_max_heap_size(MEMORY)
            .and_then(|()| eval.set_max_tick_count(limits.steps));
        let ended = limited
            .map_err(starlark::Error::from)
            .and_then(|()| eval.eval_module(script, &GLOBALS));
        (ended.map(drop), eval.get_total_tick_count())
    });
    let run = RUN.take();
    let next = match ended {
        Ok(()) => Next::End(run.output),
        Err(error) if waits(&error) => Next::Wait(run.waiting),
        Err(error) if steps > limits.steps => {
            return Err(ScriptError {
                position: error.span().map(position),
                fault: ScriptFault::TooManySteps(limits.steps),
            });
        }
        Err(error) => return Err(told(&error)),
    };
    Ok(Progress {
        phases: run.phases,
        log: run.log,
        next,
    })
}

thread_local! {
    /// Of the script that this thread runs, from its first line to its last. Handing it to the
    /// interpreter instead would take an unsafe trait.
    static RUN: RefCell<Run> = RefCell::default();
}

/// What the building blocks know and note while a script runs.
#[derive(Default)]
struct Run {
    answers: Answers,
    limits: Limits,
    /// How many times `agent` was called.
    calls: usize,
    /// How many items `parallel` and `pipeline` have worked on. The interpreter does not count them
    /// as steps.
    items: u64,
    /// How many building blocks with a place there were so far, on each level down to this one.
    /// In between are the numbers of the items.
    place: Vec<usize>,
    /// The duty and entry of those who have a name.
    named: HashMap<String, (String, Option<String>)>,
    phase: Option<String>,
    phases: Vec<String>,
    log: Vec<ScriptLine>,
    output: String,
    waiting: Vec<ScriptCall>,
}

impl Run {
    fn new(answers: Answers, limits: Limits) -> Self {
        Self {
            answers,
            limits,
            place: vec![0],
            ..Self::default()
        }
    }

    fn begin(&mut self, phase: String) {
        if !self.phases.contains(&phase) {
            self.phases.push(phase.clone());
        }
        self.phase = Some(phase);
    }

    fn next_place(&mut self) -> String {
        *self.place.last_mut().expect("the outermost level stays") += 1;
        let numbers: Vec<_> = self.place.iter().map(usize::to_string).collect();
        numbers.join(".")
    }

    /// From here on, places are inside of this item.
    fn enter(&mut self, index: usize) -> Result<(), Stop> {
        self.items += 1;
        if self.items > self.limits.steps {
            return Err(ScriptFault::TooManySteps(self.limits.steps).into());
        }
        self.place.extend([index + 1, 0]);
        Ok(())
    }

    /// The result of the next call, or why there is none. The call is noted if it has to wait.
    fn ask(&mut self, job: ScriptJob, position: Option<ScriptPosition>) -> Result<Json, Stop> {
        let place = self.next_place();
        self.calls += 1;
        if self.calls > self.limits.agents {
            return Err(ScriptFault::TooManyAgents(self.limits.agents).into());
        }
        if let Some(name) = &job.name {
            let first = || (job.duty.clone(), job.entry.clone());
            let (duty, entry) = self.named.entry(name.clone()).or_insert_with(first);
            if (&*duty, &*entry) != (&job.duty, &job.entry) {
                return Err(ScriptFault::TwoWithOneName(name.clone()).into());
            }
        }
        match self.answers.get(&place) {
            Some(answer) if answer.job != job => Err(ScriptFault::Changed.into()),
            Some(answer) => match &answer.result {
                Ok(result) => Ok(result.clone()),
                Err(why) => {
                    let why = why.clone();
                    Err(ScriptFault::AgentFailed { place, why }.into())
                }
            },
            None => {
                form(&job.schema).map_err(ScriptFault::Wrong)?;
                let phase = self.phase.clone();
                self.waiting
                    .push(ScriptCall::new(place, phase, job).at(position));
                Err(Stop::Waiting)
            }
        }
    }
}

#[starlark_module]
fn building_blocks(builder: &mut GlobalsBuilder) {
    fn phase(name: String) -> starlark::Result<NoneType> {
        RUN.with_borrow_mut(|run| run.begin(name));
        Ok(NoneType)
    }

    fn log(#[starlark(args)] values: UnpackTuple<Value>) -> starlark::Result<NoneType> {
        let text = line(values);
        RUN.with_borrow_mut(|run| {
            let phase = run.phase.clone();
            run.log.push(ScriptLine { phase, text });
        });
        Ok(NoneType)
    }

    fn print(#[starlark(args)] values: UnpackTuple<Value>) -> starlark::Result<NoneType> {
        let text = line(values) + "\n";
        RUN.with_borrow_mut(|run| run.output.push_str(&text));
        Ok(NoneType)
    }

    fn agent<'v>(
        prompt: String,
        #[starlark(require = named)] duty: String,
        #[starlark(require = named, default = NoneOr::None)] schema: NoneOr<
            UnpackDictEntries<String, Value<'v>>,
        >,
        #[starlark(require = named, default = NoneOr::None)] name: NoneOr<String>,
        #[starlark(require = named, default = NoneOr::None)] entry: NoneOr<String>,
        #[starlark(require = named)] on_failure: Option<Value<'v>>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> starlark::Result<Value<'v>> {
        let schema = match schema {
            NoneOr::None => Map::from_iter([("type".to_owned(), json!("string"))]),
            NoneOr::Other(schema) => schema
                .entries
                .into_iter()
                .map(|(key, value)| Ok((key, value.to_json_value()?)))
                .collect::<starlark::Result<_>>()?,
        };
        let job = ScriptJob {
            prompt,
            duty,
            schema,
            name: name.into_option(),
            entry: entry.into_option(),
        };
        let position = eval.call_stack_top_location().as_ref().map(position);
        let result = RUN.with_borrow_mut(|run| run.ask(job, position));
        match (result, on_failure) {
            (Ok(result), _) => Ok(eval.heap().alloc(result)),
            (Err(Stop::Fault(ScriptFault::AgentFailed { .. })), Some(instead)) => Ok(instead),
            (Err(stop), _) => Err(stop.into()),
        }
    }

    fn parallel<'v>(
        items: Value<'v>,
        function: Value<'v>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> starlark::Result<Value<'v>> {
        each(items, function, true, eval)
    }

    fn pipeline<'v>(
        items: Value<'v>,
        function: Value<'v>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> starlark::Result<Value<'v>> {
        each(items, function, false, eval)
    }
}

/// The function's results for all items. When an item has to wait for an agent, those after it have
/// their turn only if they work `at_once`.
fn each<'v>(
    items: Value<'v>,
    function: Value<'v>,
    at_once: bool,
    eval: &mut Evaluator<'v, '_, '_>,
) -> starlark::Result<Value<'v>> {
    let items = items.iterate(eval.heap())?;
    let (level, phase) = RUN.with_borrow_mut(|run| {
        run.next_place();
        (run.place.len(), run.phase.clone())
    });
    let mut results = Vec::new();
    let mut waiting = None;
    for (index, item) in items.enumerate() {
        RUN.with_borrow_mut(|run| run.enter(index))?;
        let result = eval.eval_function(function, &[item], &[]);
        RUN.with_borrow_mut(|run| {
            run.place.truncate(level);
            run.phase.clone_from(&phase);
        });
        match result {
            Ok(result) => results.push(result),
            Err(error) if at_once && waits(&error) => waiting = Some(error),
            Err(error) => return Err(error),
        }
    }
    match waiting {
        Some(error) => Err(error),
        None => Ok(eval.heap().alloc(results)),
    }
}

/// With what a building block ends the script, for this time or for good. A script has no way to
/// catch it.
#[derive(Debug, thiserror::Error)]
enum Stop {
    #[error("waiting for an agent")]
    Waiting,
    #[error(transparent)]
    Fault(#[from] ScriptFault),
}

impl From<Stop> for starlark::Error {
    fn from(stop: Stop) -> Self {
        Self::new_other(stop)
    }
}

fn stop(error: &starlark::Error) -> Option<&Stop> {
    match error.kind() {
        starlark::ErrorKind::Other(error) => error.downcast_ref(),
        _ => None,
    }
}

fn waits(error: &starlark::Error) -> bool {
    matches!(stop(error), Some(Stop::Waiting))
}

fn told(error: &starlark::Error) -> ScriptError {
    ScriptError {
        position: error.span().map(position),
        fault: match stop(error) {
            Some(Stop::Fault(fault)) => fault.clone(),
            _ => {
                let mut text = error.without_diagnostic().to_string();
                if text.contains("unexpected string literal") {
                    text.push_str(
                        " (in Starlark adjacent string literals do not concatenate; join them with `+`)",
                    );
                }
                ScriptFault::Wrong(text)
            }
        },
    }
}

fn position(span: &FileSpan) -> ScriptPosition {
    let begin = span.resolve_span().begin;
    ScriptPosition {
        line: begin.line + 1,
        column: begin.column + 1,
    }
}

fn line(values: UnpackTuple<Value>) -> String {
    let words: Vec<_> = values.items.into_iter().map(Value::to_str).collect();
    words.join(" ")
}
