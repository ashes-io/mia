// Selects the options with these values or labels, as a user would. Returns `problem`, or the
// labels of what is selected.
function (wanted) {
    if (!(this instanceof HTMLSelectElement)) return { problem: 'it is not a selection list' }
    if (this.disabled) return { problem: 'it is disabled' }
    const options = [...this.options]
    const chosen = wanted.map(name =>
        options.find(option => option.value === name) ?? options.find(option => option.label === name))
    const missing = chosen.indexOf(undefined)
    if (missing >= 0) return { problem: `it has no option ${JSON.stringify(wanted[missing])}` }
    for (const option of options) option.selected = chosen.includes(option)
    for (const type of ['input', 'change']) this.dispatchEvent(new Event(type, { bubbles: true }))
    return { selected: [...this.selectedOptions].map(option => option.label) }
}
