what-should-be-different = What should be different?
comment-on-a-line = Comment
comment-on-change = Comment on change (C)
finish-comment-before-landing = Finish or cancel your comment first.
show-or-hide-changed-files = Show or hide changed files
file-with-comments = { $count ->
    [one] { $file }, 1 comment
   *[other] { $file }, { $count } comments
}
delete-the-comment = Delete
add-comment = Add comment
please-see-to-these = I have looked at your changes. Please see to this:
what-to-write-about-changes = What the change does, and why
what-becomes-of-the-changes = What becomes of the changes
have-the-worker-resolve-it = Have the worker resolve it
commit-the-changes = Commit
open-a-pull-request = Open a pull request
more-choices = More
put-the-changes-off = Not yet
commit-only = Commit only
discard-the-changes-and-ask = Discard…
discard-the-changes = Discard
looking-at-what-is-lost = Looking at what would be lost
title-of-the-pull-request = Title
text-of-the-pull-request = Text
commit-message = Commit message
being-written = Being written
have-it-written = Have it written
nothing-is-lost = All of it is also somewhere else, so nothing is lost.
no-writer-is-chosen = No agent is ready to write this yet. Install or set up an agent in the settings, under Agents.
pull-request-is-a-draft = a draft
pull-request-is-open = open
pull-request-is-closed = closed
checks-running = checks running
checks-have-passed = checks passed
waits-for-a-review = waits for a review
changes-are-approved = approved
the-whole-file = The whole file
side-by-side = Before and after side by side
find-in-the-file = Find in the file (Ctrl F)
file-is-seen = Seen
mark-as-seen = Mark as seen until it changes, and go on (Space)
mark-as-not-seen = Not seen yet (Space)
submodule-is-at-another-commit = The submodule is at another commit.
the-file-is-empty = The file is empty.
file-can-be-run-now = It can be run as a program now.
file-can-no-longer-be-run = It can no longer be run as a program.
lines-are-the-same = Its lines are the same.
session-has-no-project = This session belongs to no project.
no-changes = No changes
where-changes-of-workers-are = What the workers of this bot change can be looked through here.
changes-of-workers = Changes of workers
these-changes-are-merged = These changes are merged
these-changes-are-discarded = These changes are discarded
the-changes-cannot-be-shown = The changes cannot be shown
changes-need-git = Changes need Git
why-changes-need-git = Mia compares the files with the last commit, and the folder of this project is not a Git repository.
open-on-github = Open on GitHub
files-that-changed = Changed files
looking-at-the-changes = Looking at the changes
changes-appear-here = What the worker changes appears here at once.
uncommitted-changes-appear-here = What is not committed yet in the folder of the project appears here at once, whoever has changed it.
everything-not-committed-in = Everything not committed yet in { $place }
target-is-missing = There is no branch to merge into
files-seen = { NUMBER($seen) } of { NUMBER($count) } seen
files-left-out = { $count ->
    [one] 1 file you had changed but not committed when it began is not in here
   *[other] { $count } files you had changed but not committed when it began are not in here
}
merge-into = Merge into { $target }
open-pull-request-to = Open a pull request to { $target }
update-pull-request = Push it to pull request #{ $number }
send-comments = { $count ->
    [one] Send 1 comment to the worker
   *[other] Send { $count } comments to the worker
}
send-comments-to = { $count ->
    [one] Send 1 comment to { $name }
   *[other] Send { $count } comments to { $name }
}
discuss-with = Send to { $bot }
writer-failed = Nobody could write it: { $error }
line-of-a-file = line { $number }
line-before-the-change = line { $number } (before the change)
place-of-a-comment = `{ $path }`, { $from }:
place-of-a-long-comment = `{ $path }`, from { $from } to { $to }:
is-not-text = Not a text: { $sizes }
too-large-to-be-shown = Too large to be shown: { $sizes }
nothing-new-for = Nothing new for { $target }
target-has-all-of-it = { $target } has all of it already
fits-into = Fits into { $target }
still-fits-into = { $target } has moved on, and this still fits into it
conflicts-with = Conflicts with { $target } in { $files }
file-that-is-seen = { $file }, seen
please-resolve-conflicts =
    `{ $target }` has moved on, and both it and your branch have changed the same places in these files:

    { $files }

    Merge `{ $target }` into your branch, resolve the conflicts so that both sides keep their meaning, test the result, commit it, and report again.
files-without-a-commit = { $count ->
    [one] 1 file that is not committed
   *[other] { $count } files that are not committed
}
commits-only-here = { $count ->
    [one] 1 commit that exists only here
   *[other] { $count } commits that exist only here
}
folders-with-a-repository = { $count ->
    [one] 1 folder with a repository of its own
   *[other] { $count } folders with repositories of their own
}
lost-for-good = This is lost for good: { $things }.
pull-request-is = Pull request #{ $number }: { $state }
show-changes = Show changes
count-of-files = { $count ->
    [one] 1 file
   *[other] { $count } files
}
enlarge = Enlarge
back-to-the-side = Back to the side
mission-is-done = The mission is done. What becomes of the changes?
mission-ended-early = The mission ended before all was done. What becomes of the changes?
have-the-mission-resolve-it = Have the team resolve it
send-comments-to-mission = { $count ->
    [one] Send 1 comment to the team
   *[other] Send { $count } comments to the team
}
parts-of-the-mission = Items
not-audited-yet = Not audited yet
built-by = Built by { $who }
part-put-off = Put off
part-stayed-open = Stayed open
judged-by = { $duty } by { $who }: { $checked }
same-agent = Same agent
same-agent-and-model = Same agent and model
lines-added-and-removed = +{ NUMBER($added) } −{ NUMBER($removed) }
