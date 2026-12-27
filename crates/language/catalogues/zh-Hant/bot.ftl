# A bot, what it is made of, and its files.

# The files that the user and the bot both write.
identity = 身份
memory = 記憶
instructions = 工作階段指令
what-instructions-are = 工作階段啟動時傳送給agent的完整英文系統提示詞原文與Mia工具。
view-instructions = 檢視指令原文
instructions-of = 工作階段指令 · { $session }
mia-tools = Mia工具
no-instructions-for-session = Mia未向該工作階段附加額外指令。
copied-instructions = 已複製
write-the-file = 編寫
done-with-the-file = 完成
button-of-file = { $button }{ $file }
file-changed-while-you-wrote = 編輯期間檔案已被修改
how-versions-differ = 加號為你的版本獨有，減號為檔案獨有。
keep-my-version = 保留我的版本
take-that-of-the-file = 使用檔案中的版本
put-both-in-the-editor = 兩份都放入編輯框

# What a bot is asked for when it is made.
bot-needs-a-name = 請輸入名稱
another-bot-has-this-name = 已有同名bot
what-it-is-for = 職責
what-it-may-do = 權限
only-the-agent-decides = 由agent自行決定
chat-is-mias-own-view = 聊天是Mia的介面，終端機是agent內建的介面
asking-for-models = 正在向{ $agent }查詢模型…

# Whether its agent can run on this machine.
agent-is-installed = 已安裝
agent-is-too-old = 版本太舊
agent-does-not-run = 無法執行
how-to-install-it = 安裝方法
install-it = 未安裝{ $agent }。安裝並登入後，才能用它啟動工作階段。
no-such-program = 找不到程式{ $program }

bot-goes-with = 將一併刪除：{ $things }。存有身份和筆記的資料夾會保留，worker尚未合併的改動也會保留。
project-goes-with = bot在該專案中的內容將一併刪除：{ $things }。專案資料夾及其內容不受影響，bot的筆記也會保留。
project-goes-alone = 資料夾及其內容不受影響。
sessions-that-go = { $count }個工作階段及其全部內容
open-items-that-go = { $count }個未完成的事項
automations-that-go = { $count }個自動化
missions-that-go = { $count }個任務

# On the page of a new bot: to begin with no template.
someone-else = 空白
from-an-empty-page = 不使用範本，自行設定。

# On the profile of a bot.
talk-to-it = 對話
items-done = 已完成
tokens-today = 今日用量

what-is-it-called = 輸入名稱
position = 職位
example-of-a-position = 職位，例如：工程師

# The projects it works in, on its profile.
where-it-works = 各專案的對話、事項、worker與記憶相互獨立。
no-project = 不分專案
add-to-a-project = 加入專案
pause-in = 在{ $project }中暫停
go-on-in = 在{ $project }中繼續
pause-outside-projects = 暫停專案以外的工作
go-on-outside-projects = 繼續專案以外的工作
take-out-of = 移出{ $project }
take-it-out = 移出
take-out-of-question = 將{ $bot }移出{ $project }？
leaving-goes-with = 將一併刪除：{ $things }。該專案中的筆記會保留，worker尚未合併的改動也會保留。

what-for-in-a-sentence = 用一句話描述職責
a-habit-can-be-changed = 按時喚醒執行，可在「自動化」中修改。
by-itself = 自動執行
it-begins-when-told = 建立後由你發起工作，以上設定可隨時修改。
begin-with = 選擇範本
what-an-identity-is = 定義身份、工作方式與禁止事項，bot會最先讀取。
no-identity-yet = 尚未填寫。僅有職責也能工作，補充你的要求後效果更好。
how-it-works = 執行方式
randomize-bot = 隨機
create-the-bot = 建立
pause = 暫停
only-you-and-bots-wake-it = 僅由你和其他bot喚醒。
what-wakes-it = 無需你操作即可喚醒。
what-topics-are = 按主題整理的記錄，需要時讀取。
topics = 專題
nothing-yet = 尚未填寫。
what-a-memory-is = 供日後使用的記錄，由bot維護，你也可以修改。
nothing-noted-yet = 暫無記錄。
create-named = 建立{ $name }
change-agent-question = 將{ $bot }改用{ $agent }執行？
a-new-conversation-begins = { $agent }不了解你與{ $bot }之前的對話，因此將開始新對話。原有內容仍可檢視，{ $bot }的身份與記憶保持不變。
change-to = 改用{ $agent }
keep-named = 保留{ $name }
delete-named = 刪除{ $name }
delete-named-question = 刪除{ $name }？
