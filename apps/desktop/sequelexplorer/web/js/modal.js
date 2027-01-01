/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// Dialogs and menus

let modalFocus = null;

let backdropPressed = false;

export const modalMembers = {
    modalElement() {
        return this.activeModal ? this.$refs[`${this.activeModal}Dialog`] : null;
    },

    openModal(name, opener = document.activeElement) {
        if (this.activeModal) return false;
        modalFocus = opener;
        this.activeModal = name;
        this.closeMenus();
        this.$nextTick(() => {
            const dialog = this.modalElement();
            const input = dialog.querySelector('input:not([type="radio"]):not([type="checkbox"]), select');
            (input && input.getClientRects().length > 0 && name !== 'connection' ? input : dialog).focus();
        });
        return true;
    },

    closeModal() {
        if (!this.activeModal) return;
        this.activeModal = '';
        const previousFocus = modalFocus;
        modalFocus = null;
        this.$nextTick(() => {
            if (previousFocus && document.contains(previousFocus)) previousFocus.focus();
        });
    },

    // Closes the active dialog from its close button, the backdrop, or the Escape key
    // A click on the backdrop only closes the dialog when the press also started there, so drag
    // selecting text in a dialog input and releasing outside of it keeps the dialog open
    onBackdropMouseDown(event) {
        backdropPressed = event.target === event.currentTarget;
    },

    onBackdropClick() {
        if (backdropPressed) this.dismissModal();
        backdropPressed = false;
    },

    dismissModal() {
        if (this.activeModal === 'connection') this.closeConnectionDialog();
        if (this.activeModal === 'row') this.closeRowDialog();
        if (this.activeModal === 'users') this.closeUsersDialog();
        if (this.activeModal === 'form') this.closeFormDialog();
    },

    handleModalKeydown(event) {
        if (event.key === 'Escape') {
            event.preventDefault();
            event.stopPropagation();
            this.dismissModal();
        } else if (event.key === 'Tab') {
            const dialog = this.modalElement();
            const controls = Array.from(
                dialog.querySelectorAll('button, input, select, textarea, a[href], [tabindex]'),
            ).filter((element) => !element.disabled && element.tabIndex >= 0 && element.getClientRects().length > 0);
            const first = controls[0] || dialog;
            const last = controls[controls.length - 1] || dialog;
            if (document.activeElement === dialog || document.activeElement === (event.shiftKey ? first : last)) {
                event.preventDefault();
                (event.shiftKey ? last : first).focus();
            }
        }
    },

    menuStyle(menu) {
        return menu ? { left: `${menu.x}px`, top: `${menu.y}px` } : {};
    },

    closeMenus() {
        // Hidden menus keep their elements, so drop the focus of a clicked item
        if (document.activeElement && document.activeElement.closest('.menu')) document.activeElement.blur();
        if (!this.isRowActionRunning) this.rowMenu = null;
        this.tableMenu = null;
        this.connectionMenu = null;
    },

    openFormDialog(form) {
        if (this.activeModal) return;
        this.formError = '';
        this.form = {
            name: '',
            withData: true,
            characterSet: '',
            collation: '',
            ...form,
        };
        this.openModal('form');
    },

    closeFormDialog() {
        if (this.isSubmittingForm) return;
        if (this.activeModal === 'form') this.closeModal();
    },
};
