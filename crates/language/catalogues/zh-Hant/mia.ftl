cannot-open-window = 無法開啟Mia的視窗
no-desktop = 未找到桌面環境，Mia需要Wayland或X11。
closed-desktop = 無法連線桌面：{ $reason }
no-graphics = 沒有可用的圖形驅動。請安裝顯示卡的Vulkan驅動，然後重新啟動Mia。Debian、Ubuntu和Fedora上的套件名稱是mesa-vulkan-drivers，NVIDIA官方驅動已包含。（{ $reason }）
quitting-cuts-off = 仍有工作進行中，執行mia quit --now可中斷工作並結束。
not-debugged = Mia已在執行，但未啟用--debug。請先執行mia quit結束。
opens-later = Mia稍後開啟
older-mia-works = 更新前的Mia仍在工作，完成後新版會自動開啟。執行mia quit --now可立即結束。

mia-crashed = Mia上次執行時發生內部錯誤，錯誤報告不含你的工作內容。
open-the-report = 開啟報告
silent-shell = { $shell }未能執行完設定檔，Mia可能找不到你的agent和金鑰。請修復設定檔，或從終端機啟動Mia。
service-returns = 背景服務已停止，正在重新啟動
service-stops-again = 背景服務再次停止
service-lost = 背景服務無法啟動：{ $reason }
service-is-back = 背景服務已恢復，中斷的工作可以繼續

usage =
    用法： mia [OPTIONS] [FOLDER]    開啟視窗，把這個資料夾作為專案
           mia [OPTIONS] quit        結束Mia，有工作進行時先詢問
           mia [OPTIONS] quit --now  結束Mia，中斷正在進行的工作
           mia [OPTIONS] service     不開視窗執行，直到沒有事情可做
           mia [OPTIONS] devices     檢視或修改其他裝置的連線權限（on、off、pair、turn-away）
           mia [OPTIONS] connect CODE [--name NAME]
                                     將這台電腦與另一台電腦上的Mia配對
           mia [OPTIONS] disconnect [--all | NAME]
                                     移除已配對的電腦，改在這台電腦上工作
           mia [OPTIONS] env [use|rename|remove]
                                     檢視或切換這台電腦與已配對的遠端環境
           mia [OPTIONS] mcp         供MCP客戶端檢視和操作以--debug執行的Mia
           mia --version

    選項：
           --data DATA               所有資料都放在這個資料夾，與其他Mia互不相干
           --debug                   允許你的任何程式透過`mia mcp`檢視和操作視窗，
                                     如同你本人。Mia不會把這件事告訴它的agent，也會拒絕
                                     它們，但它們以你的身份執行：使用--debug時，只交給
                                     它們你放心讓它們自己做的工作

    供agent和Mia自己使用：
           mia mcp                   向啟動它的agent提供Mia的工具
           mia hook [--wait] EVENT   把agent的hook轉交給Mia，或者等待訊息
           mia keep PROGRAM ...      變成這個程式，但在Mia結束時一起結束
           mia ask SHELL             變成這個shell，讓它說出自己的環境
           mia tell                  說出環境
           mia workflow              執行工作流的腳本，直到需要agent
           mia start                 啟動服務，可以連線後返回
           mia serve [SHELL]         在現有的環境裡作為服務執行
           mia window CALL           為這次呼叫開啟一個視窗
no-home-folder = 沒有家目錄，無處存放資料
mia-has-just-ended = Mia剛剛結束
