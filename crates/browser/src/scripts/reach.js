// Brings the element into view. Returns why it cannot be pressed there: `hidden`, or what covers it.
async function () {
    this.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' })
    const place = () => [...this.getClientRects()].find(box => box.width && box.height)
    const same = (a, b) => a?.x === b?.x && a?.y === b?.y
    // It may still be moving.
    let box = place()
    for (let frame = 0; frame < 60; frame++) {
        await new Promise(requestAnimationFrame)
        const before = box
        box = place()
        if (same(before, box)) break
    }
    if (!box) return { hidden: true }
    const top = this.getRootNode().elementFromPoint(box.x + box.width / 2, box.y + box.height / 2)
    const isOwn = this.contains(top) || top?.closest('label')?.control === this
    const holdsIt = top?.contains(this) && top.getRootNode() !== this.getRootNode()
    if (!top || isOwn || holdsIt) return {}
    return { covered: top.outerHTML.slice(0, top.outerHTML.indexOf('>') + 1) }
}
