// Runs in every document beside the page's own scripts, which cannot see it. It keeps links to
// other programs from taking the page away, and the browser's own menu from opening, and tells
// mia of both. Whatever the page does with a click itself has happened before this looks.
function (inside) {
    const linkOf = event => event.composedPath().find(node => node instanceof HTMLAnchorElement && node.href)
    const tell = message => toldByPage(JSON.stringify(message))

    addEventListener('click', event => {
        const link = linkOf(event)
        if (!link || event.defaultPrevented || inside.includes(link.protocol)) return
        event.preventDefault()
        tell({ ledOut: link.href })
    })

    addEventListener('contextmenu', event => {
        if (event.defaultPrevented) return
        event.preventDefault()
        const [target] = event.composedPath()
        const isField = target.matches?.('input, textarea') && !target.readOnly && !target.disabled
        const selected = isField ? target.selectionStart !== target.selectionEnd : !getSelection().isCollapsed
        tell({ menu: {
            link: linkOf(event)?.href ?? null,
            can_copy: selected,
            can_paste: Boolean(isField || target.isContentEditable),
        } })
    })
}
