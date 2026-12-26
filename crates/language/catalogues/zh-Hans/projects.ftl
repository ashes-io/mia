# The page of the projects.

trust-it = 信任
trusted = 已信任：可在此启动agent
not-trusted = 未信任：文件夹中可能带有自动运行的hook和服务，因此不在此启动agent
path-of-the-folder = 文件夹路径
choose-a-folder = 选择…
add-project = 添加项目
no-such-folder = 找不到此文件夹。请输入完整路径，例如/home/you/project。
folder-is-a-project-already = 此文件夹已添加。
remove-this = 移除{ $name }
remove-from-mia = 将{ $name }从Mia移除？

# What deleted workers have left in a project.

left-by-a-worker = 由已删除的worker留下。
changes-in-no-commit = { $files }的改动尚未提交。
commits-on-no-other-branch = { $count ->
    [1] 提交“{ $last }”不在其他分支上。
   *[other] 有{ $count }个提交不在其他分支上，最后一个是“{ $last }”。
}
repositories-not-looked-into = 其中有单独的仓库，Mia未查看其内容：{ $folders }。
and-then = { $first }{ $next }

delete-worktree = 删除…
delete-worktree-question = 删除{ $branch }及其文件夹？
delete-for-good = 彻底删除
copy-branch-and-path = 复制分支和路径
