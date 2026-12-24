// What the element holds now. Passwords are kept from the agent.
function () {
    return this.type === 'password' ? null : this.value ?? this.textContent
}
