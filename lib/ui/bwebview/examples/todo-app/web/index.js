/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import 'petite-ui/base.css';
import 'petite-ui/controls.css';
import { createApp } from 'petite-ui';
import './index.css';

// Polyfills
if (!crypto.randomUUID) {
    crypto.randomUUID = () =>
        'xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx'.replace(/[xy]/g, (c) => {
            const r = (Math.random() * 16) | 0;
            return (c === 'x' ? r : (r & 0x3) | 0x8).toString(16);
        });
}

window.addEventListener('contextmenu', (event) => event.preventDefault());

createApp({
    todos: [],
    input: '',

    addTodo(e) {
        e.preventDefault();
        if (this.input.trim() === '') return;

        this.todos.push({
            id: crypto.randomUUID(),
            text: this.input,
            completed: false,
        });
        this.input = '';
        this.saveTodos();
    },

    removeCompleted(e) {
        e.preventDefault();
        this.todos = this.todos.filter((todo) => !todo.completed);
        this.saveTodos();
    },

    completeTodo(index, completed) {
        this.todos[index].completed = completed;
        this.saveTodos();
    },

    async loadTodos() {
        const { todos } = await window.ipc.request({ type: 'getTodos' });
        this.todos = todos;
    },

    saveTodos() {
        window.ipc.send({ type: 'updateTodos', todos: this.todos });
    },
}).mount('#app');
