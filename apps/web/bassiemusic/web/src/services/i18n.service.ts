/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { effect, signal } from '@preact/signals';
import en from '../i18n/en.json';
import nl from '../i18n/nl.json';

export type TranslationKey = keyof typeof en;

const TRANSLATIONS: Record<string, Record<TranslationKey, string>> = { en, nl };

const DATE_FORMAT: Intl.DateTimeFormatOptions = { day: 'numeric', month: 'long', year: 'numeric' };
const TIME_FORMAT: Intl.DateTimeFormatOptions = { hour: '2-digit', minute: '2-digit' };

const baseLanguage = (locale: string) => locale.split('-')[0];

// The first language of the browser that has translations
function systemLanguage(): string {
    return navigator.languages.map(baseLanguage).find((language) => language in TRANSLATIONS) ?? 'en';
}

export const $language = signal(systemLanguage());

// The html element tells screen readers and translators the language
effect(() => {
    document.documentElement.lang = $language.value;
});

// Sets a language, or the one of the browser with `system`
export function setLanguage(language: string) {
    $language.value = language === 'system' ? systemLanguage() : language in TRANSLATIONS ? language : 'en';
}

// Replaces {0}, {1}, ... in the translation with the arguments
export function t(key: TranslationKey, ...args: (string | number)[]): string {
    return TRANSLATIONS[$language.value][key].replace(/\{(\d+)\}/g, (_, i) => `${args[parseInt(i)] ?? ''}`);
}

type CountKey = TranslationKey extends infer Key ? (Key extends `${infer Name}.other` ? Name : never) : never;

// Translates a number of items, like `1 track` and `2 tracks`
export function tn(key: CountKey, count: number): string {
    return t(`${key}.${count === 1 ? 'one' : 'other'}`, formatNumber(count));
}

// The first error of a field in the validation report of the server, whose errors are codes with an
// optional value like `length_max:128`
export function errorText(report: Record<string, string[]> | null, field: string): string | undefined {
    const error = report?.[field]?.[0];
    if (!error) return undefined;
    const [code, ...value] = error.split(':');
    const key = `error.${code}`;
    return key in en ? t(key as TranslationKey, value.join(':')) : t('error.unknown');
}

// Use the regional style of the browser, like British dates for en-GB
function locale(): string {
    return navigator.languages.find((locale) => baseLanguage(locale) === $language.value) ?? $language.value;
}

export function formatDate(date: string): string {
    return new Date(date).toLocaleDateString(locale(), DATE_FORMAT);
}

export function formatDateTime(date: string): string {
    return new Date(date).toLocaleString(locale(), { ...DATE_FORMAT, ...TIME_FORMAT });
}

export function formatNumber(value: number): string {
    return value.toLocaleString(locale());
}

// The date of a release, which can be only a year or month
export function formatReleaseDate(date: string): string {
    return /^\d{4}-\d{2}-\d{2}$/.test(date) ? formatDate(`${date}T00:00:00`) : date;
}

// A long duration like `1 hr 12 min`
export function formatLongDuration(ms: number): string {
    const minutes = Math.max(1, Math.round(ms / 60000));
    const hours = Math.floor(minutes / 60);
    if (hours === 0) return t('duration.minutes', minutes);
    return t('duration.hours', formatNumber(hours), minutes % 60);
}
