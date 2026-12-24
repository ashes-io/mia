// Prepares the element to take text in place of what it holds. Returns why it cannot, or `true`
// if it has the text already, because nobody types into a field of its kind.
function (text) {
    if (this.disabled) return 'it is disabled'
    if (this.readOnly) return 'it is read-only'
    const isInput = this instanceof HTMLInputElement
    const set = ['color', 'date', 'datetime-local', 'month', 'range', 'time', 'week']
    if (isInput && set.includes(this.type)) {
        this.value = text
        if (this.value !== text) return `this is not how a ${this.type} is written`
        for (const type of ['input', 'change']) this.dispatchEvent(new Event(type, { bubbles: true }))
        return true
    }
    const pressed = ['button', 'checkbox', 'file', 'image', 'radio', 'reset', 'submit']
    const isText = isInput ? !pressed.includes(this.type) : this instanceof HTMLTextAreaElement
    if (!isText && !this.isContentEditable) return 'it does not hold text'
    this.focus()
    if (isText) this.select()
    else getSelection().selectAllChildren(this)
}
