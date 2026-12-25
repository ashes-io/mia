overview = 概要
who-is-at-work = { $needs ->
    [0] { NUMBER($busy) }人が作業中
   *[other] { NUMBER($busy) }人が作業中、{ $needs }人があなたを待っています
}
everybody = すべて { NUMBER($count) }
only-those-who-wait = あなた待ち { NUMBER($count) }
nobody-is-at-work = 作業中の人はいません
who-is-shown-here = 作業中、あなた待ち、ほかの人待ちのメンバーがここに表示されます。
your-session = あなたのセッション
worker-of = { $bot }のワーカー
needs-you-now = あなた待ち
