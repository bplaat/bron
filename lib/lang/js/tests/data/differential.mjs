/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { createContext, runInContext } from 'node:vm';

// Only generated, self-contained programs go into the VM. Keep each on one
// line so the Rust test can print a failing case verbatim.
let seed = 0x85ebca6b;
function random() {
    seed ^= seed << 13;
    seed ^= seed >>> 17;
    seed ^= seed << 5;
    return seed >>> 0;
}

const pick = (items) => items[random() % items.length];
const operators = [
    '+',
    '-',
    '*',
    '/',
    '%',
    '&',
    '|',
    '^',
    '<<',
    '>>',
    '>>>',
    '<',
    '>',
    '<=',
    '>=',
    '===',
    '!==',
    '==',
    '!=',
    '&&',
    '||',
    '??',
];
const atoms = [
    'undefined',
    'null',
    'true',
    'false',
    'NaN',
    'Infinity',
    '-Infinity',
    '-0',
    '0',
    "''",
    "'0'",
    "'2'",
    "'hi'",
];
function expression(depth) {
    if (!depth) return random() % 3 ? pick(atoms) : String(random() | 0);
    return `(${expression(depth - 1)} ${pick(operators)} ${expression(depth - 1)})`;
}

function program(i) {
    const a = random() % 10000;
    const b = random() % 10000;
    const c = random() % 10000;
    const array = `[${a},${b},${c}]`;
    switch (i % 10) {
        case 0:
            return `let x=${a}, calls=0; function f(){calls++;return ${b}} x ${pick(['&&=', '||=', '??=', '+=', '*='])} f(); [x,calls].join()`;
        case 1:
            return `let seen=[]; let a=${array}; a.forEach((v,i)=>{seen.push(v+i); a[i]=v*2}); [seen,a].join('|')`;
        case 2:
            return `let a=${array}; a.map(x=>x%13).filter(x=>x>${c % 8}).reduce((x,y)=>x+y,0)`;
        case 3:
            return `function counter(n){return (v=1)=>n+=v} let f=counter(${a}); [f(),f(${b}),f(${c})].join()`;
        case 4:
            return `let a=${array}; let i=${a % 3}; a[i++] += ${b}; [i,a].join('|')`;
        case 5:
            return `class Item {constructor(x){this.x=x} move(y){this.x+=y}} let o=new Item(${a}); o.move(${b}); o.x`;
        case 6:
            return `const x=${a}; ${pick(['x++', 'null.x', 'missing', 'Array(-1)', 'throw new Error()', 'x'])}`;
        case 7:
            return `let a=${array}; a.splice(${(a % 9) - 4},${b % 4},${c}); a.reverse().join()`;
        default:
            return expression(3);
    }
}

function encode(v) {
    if (typeof v === 'number' && Object.is(v, -0)) return 'number:-0';
    return typeof v + ':' + String(v);
}

let context;
const seen = new Set();
for (let i = 0; i < 100000; i++) {
    if (i % 500 === 0) context = createContext();
    let code;
    do {
        code = '{' + program(i) + '}';
    } while (seen.has(code));
    seen.add(code);
    let expected;
    try {
        expected = encode(runInContext(code, context));
    } catch (e) {
        expected = 'error:' + e.name;
    }
    process.stdout.write(expected + '\t' + code + '\n');
}
