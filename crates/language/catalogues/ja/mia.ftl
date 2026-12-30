cannot-open-window = Miaのウィンドウを開けません
no-desktop = ここにはデスクトップがありません。MiaにはWaylandかX11のデスクトップが必要です。
closed-desktop = デスクトップに接続できません：{ $reason }
no-graphics = 描画に使えるドライバーが見つかりません。グラフィックカードのVulkanドライバーを入れて、Miaをもう一度起動してください。Debian、Ubuntu、Fedoraではmesa-vulkan-driversというパッケージにあり、NVIDIAの公式ドライバーには含まれています。（{ $reason }）
quitting-cuts-off = 作業中のものがあります。mia quit --nowを実行すると、中断してMiaを終了します。
not-debugged = Miaはすでに動いていますが、--debugなしで起動されています。先にmia quitで終了してください。
opens-later = Miaはしばらくしてから開きます
older-mia-works = 更新前のMiaがまだ作業中です。終わりしだい、新しいMiaが開きます。mia quit --nowを実行すると、すぐに終了します。
mia-crashed = 前回の実行中にMia自身の不具合が起きました。レポートに作業の内容は含まれていません。
open-the-report = レポートを開く
silent-shell = { $shell }がプロファイルを最後まで実行できなかったため、Miaがエージェントや鍵を見つけられないことがあります。プロファイルを直すか、ターミナルからMiaを起動してください。
service-returns = Miaのサービスが停止しました。再起動しています。
service-stops-again = Miaのサービスが、再起動後まもなくまた停止しました。
service-lost = Miaのサービスが停止し、再起動できません：{ $reason }
service-is-back = Miaのサービスが一度停止しましたが、復旧しました。中断された作業は再開できます。
usage =
    使い方： mia [OPTIONS] [FOLDER]    ウィンドウを開き、このフォルダーをプロジェクトにする
             mia [OPTIONS] quit        Miaを終了する。作業中のものがあれば先に確認する
             mia [OPTIONS] quit --now  作業を中断してMiaを終了する
             mia [OPTIONS] service     することがある間、ウィンドウなしで動く
             mia [OPTIONS] devices     ほかのコンピューターからの接続を確認・変更する（on、off、pair、turn-away）
             mia [OPTIONS] connect CODE [--name NAME]
                                       このコンピューターを別のコンピューターのMiaとペアリングする
             mia [OPTIONS] disconnect [--all | NAME]
                                       ペアリング済みの接続を削除し、このコンピューターで作業する
             mia [OPTIONS] env [use|rename|remove]
                                       このコンピューターとペアリング済み環境の一覧表示・切り替え
             mia [OPTIONS] mcp         --debugで動くMiaをMCPクライアントに見せ、操作させる
             mia --version

    オプション：
             --data DATA               すべてをこのフォルダーに置き、ほかのMiaと分ける
             --debug                   あなたのどのプログラムも`mia mcp`を通じて、あなたと
                                       同じようにウィンドウを見て使えるようにする。Miaは
                                       エージェントにはこれを伝えず、使わせもしないが、
                                       エージェントはあなたの権限で動く。--debugのときは、
                                       任せきりにできる作業だけを渡すこと

    エージェントとMia自身が使うもの：
             mia mcp                   これを起動したエージェントにMiaのツールを渡す
             mia hook [--wait] EVENT   エージェントのフックをMiaに伝える、またはメッセージを待つ
             mia keep PROGRAM ...      このプログラムになり、Miaが終わるときに一緒に終わる
             mia ask SHELL             このシェルになり、その環境を言わせる
             mia tell                  環境を言う
             mia workflow              エージェントが必要になるまでワークフローのスクリプトを実行
             mia start                 サービスを起動し、接続できるようになったら戻る
             mia serve [SHELL]         今ある環境でサービスとして動く
             mia window CALL           この呼び出しのためにウィンドウを開く
no-home-folder = データを置くホームフォルダーがありません
mia-has-just-ended = Miaは終了したところです
