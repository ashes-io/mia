# The page of the projects.

trust-it = Trust it
trusted = Trusted: agents may start here
not-trusted = Not trusted: no agent starts here, because the folder can bring hooks and servers that would run
path-of-the-folder = Path of the folder
choose-a-folder = Choose…
add-project = Add project
no-such-folder = There is no such folder. Give its full path, such as /home/you/project.
folder-is-a-project-already = This folder is already one of your projects.
remove-this = Remove { $name }
remove-from-mia = Remove { $name } from Mia?

# What deleted workers have left in a project.

left-by-a-worker = Left by a deleted worker.
changes-in-no-commit = Changes to { $files } are in no commit.
commits-on-no-other-branch = { $count ->
    [one] The commit “{ $last }” is on no other branch.
   *[other] { $count } commits are on no other branch, the last being “{ $last }”.
}
repositories-not-looked-into = Mia has not looked into the repositories inside it: { $folders }.
# One sentence after another.
and-then = { $first } { $next }

delete-worktree = Delete…
delete-worktree-question = Delete { $branch } with its folder?
delete-for-good = Delete for good
copy-branch-and-path = Copy branch and path
