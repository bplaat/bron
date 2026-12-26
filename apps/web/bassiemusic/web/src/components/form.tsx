/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type ComponentChildren } from 'preact';
import { cx } from '../utils.ts';

interface FieldProps {
    id: string;
    label: string;
    error?: string;
    help?: string;
}

function Field({ id, label, error, help, children }: FieldProps & { children: ComponentChildren }) {
    return (
        <div class="field">
            <label class="label" for={id}>
                {label}
            </label>
            <div class="control">{children}</div>
            {(error ?? help) && (
                <p class={cx('help', error && 'is-danger')} id={`${id}-help`}>
                    {error ?? help}
                </p>
            )}
        </div>
    );
}

interface TextFieldProps extends FieldProps {
    type?: 'text' | 'email' | 'password' | 'url';
    autocomplete?: 'off' | 'email' | 'username' | 'given-name' | 'family-name' | 'current-password' | 'new-password';
    // An address without https:// is allowed, so the browser doesn't check it as a URL
    inputMode?: 'url';
    autocapitalize?: 'off';
    placeholder?: string;
    required?: boolean;
    disabled?: boolean;
    autofocus?: boolean;
    value: string;
    onValue: (value: string) => void;
}

export function TextField({ id, label, error, help, type = 'text', onValue, ...props }: TextFieldProps) {
    return (
        <Field id={id} label={label} error={error} help={help}>
            <input
                {...props}
                // Preact only knows the attributes for one known type at a time
                type={type as 'text'}
                class={cx('input', error && 'is-danger')}
                id={id}
                aria-invalid={error ? 'true' : undefined}
                aria-describedby={(error ?? help) ? `${id}-help` : undefined}
                onInput={(event) => onValue(event.currentTarget.value)}
            />
        </Field>
    );
}

interface SelectFieldProps<T extends string> extends FieldProps {
    value: T;
    options: Record<T, string>;
    disabled?: boolean;
    onValue: (value: T) => void;
}

export function SelectField<T extends string>(props: SelectFieldProps<T>) {
    const { id, label, error, help, value, options, disabled, onValue } = props;
    return (
        <Field id={id} label={label} error={error} help={help}>
            <div class="select is-fullwidth">
                <select
                    id={id}
                    value={value}
                    disabled={disabled}
                    onChange={(event) => onValue(event.currentTarget.value as T)}
                >
                    {(Object.keys(options) as T[]).map((option) => (
                        <option key={option} value={option}>
                            {options[option]}
                        </option>
                    ))}
                </select>
            </div>
        </Field>
    );
}

export function SubmitButton({ loading, children, ...props }: SubmitButtonProps) {
    return (
        <button {...props} class={cx('button is-link', loading && 'is-loading')} type="submit">
            {children}
        </button>
    );
}

interface SubmitButtonProps {
    loading: boolean;
    disabled?: boolean;
    children: ComponentChildren;
}
