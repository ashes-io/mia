// Scrolls whatever holds the element and can be scrolled. Returns where it is now.
function (down) {
    const root = document.scrollingElement
    const scrolls = box =>
        box.scrollHeight > box.clientHeight && /auto|scroll/.test(getComputedStyle(box).overflowY)
    let box = this
    while (box && box !== root && !scrolls(box)) box = box.parentElement
    box ??= root
    box.scrollBy({ top: down, behavior: 'instant' })
    return { top: Math.round(box.scrollTop), height: box.scrollHeight, visible: box.clientHeight }
}
