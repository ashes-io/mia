# The page of the projects.

trust-it = 信任
trusted = 已信任：可在此啟動agent
not-trusted = 未信任：資料夾中可能帶有自動執行的hook和服務，因此不在此啟動agent
path-of-the-folder = 資料夾路徑
choose-a-folder = 選擇…
add-project = 新增專案
no-such-folder = 找不到此資料夾。請輸入完整路徑，例如/home/you/project。
folder-is-a-project-already = 此資料夾已新增。
remove-this = 移除{ $name }
remove-from-mia = 將{ $name }從Mia移除？

left-by-a-worker = 由已刪除的worker留下。
changes-in-no-commit = { $files }的改動尚未提交。
commits-on-no-other-branch = { $count ->
    [1] 提交「{ $last }」不在其他分支上。
   *[other] 有{ $count }個提交不在其他分支上，最後一個是「{ $last }」。
}
repositories-not-looked-into = 其中有單獨的儲存庫，Mia未檢視其內容：{ $folders }。
and-then = { $first }{ $next }
delete-worktree = 刪除…
delete-worktree-question = 刪除{ $branch }及其資料夾？
delete-for-good = 徹底刪除
copy-branch-and-path = 複製分支和路徑
