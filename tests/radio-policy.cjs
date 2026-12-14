// Test the packaged JavaScript policy with polkit's inputs, no privileged calls.
const fs = require('node:fs');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const [file, account] = process.argv.slice(2);
assert.ok(file && account);
let evaluate;
const polkit = {Result:{YES: 'yes'}, addRule(r) { assert.equal(evaluate, undefined); evaluate = r; }};
vm.runInNewContext(fs.readFileSync(file, 'utf8'), {polkit});
const subject = {user: account, local:true, active:true, isInGroup: g => g === 'sudo'};
const action = {id:'org.plumedrop.radio', program:'/usr/libexec/plumedrop-radio',
    user:'root', lookup(key) {return this[key];}};
assert.equal(evaluate(action, subject), 'yes');
for (const change of [{id:'org.freedesktop.policykit.exec'}, {id:'org.debian.apt.install-file'},
    {user:account}, {program:'/usr/bin/plumedrop'}, {program:undefined},
    {program:'/usr/libexec/plumedrop-radio-other'}]) {
    assert.equal(evaluate({...action,...change}, subject), undefined);
}
for (const change of [{user:'other-user'}, {local:false}, {active:false}, {isInGroup:()=>false}]) {
    assert.equal(evaluate(action, {...subject,...change}), undefined);
}
console.log('Authorization scope verified: 1 positive and 10 negative cases.');
