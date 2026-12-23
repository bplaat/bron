/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { effect, signal } from '@preact/signals';
import en from './i18n/en.json';
import nl from './i18n/nl.json';

// Translations that the apps share, mostly of error codes
const SHARED_TRANSLATIONS: Record<string, Record<string, string>> = { en, nl };

const DATE_FORMAT: Intl.DateTimeFormatOptions = {
    day: 'numeric',
    month: 'long',
    year: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
};

// Translations by language, English is the fallback for unknown languages and missing keys
export function createI18n(translations: Record<string, Record<string, string>> & { en: Record<string, string> }) {
    const baseLanguage = (locale: string) => locale.split('-')[0];

    // The first language of the browser that has translations
    function systemLanguage(): string {
        return navigator.languages.map(baseLanguage).find((language) => language in translations) ?? 'en';
    }

    const $language = signal(systemLanguage());

    // The html element tells screen readers and translators the language
    effect(() => {
        document.documentElement.lang = $language.value;
    });

    // Sets a language, or the one of the browser with `system`
    function setLanguage(language: string) {
        $language.value = language === 'system' ? systemLanguage() : language in translations ? language : 'en';
    }

    // Replaces {0}, {1}, ... in the translation with the arguments
    function t(key: string, ...args: string[]): string {
        const find = (language: string) => translations[language][key] ?? SHARED_TRANSLATIONS[language]?.[key];
        const value = find($language.value) ?? find('en') ?? key;
        return value.replace(/\{(\d+)\}/g, (_, i) => args[parseInt(i)] ?? '');
    }

    // The first error of a field in the validation report of a server, whose errors are codes with an
    // optional value like `length_max:128`
    function errorText(report: Record<string, string[]> | null | undefined, field: string): string | undefined {
        const error = report?.[field]?.[0];
        if (!error) return undefined;
        const [code, ...value] = error.split(':');
        const key = `error.${code}`;
        const text = t(key, value.join(':'));
        return text === key ? t('error.unknown') : text;
    }

    function formatDate(date: string | Date | undefined | null): string {
        if (!date) return '—';
        const d = new Date(date);
        if (isNaN(d.getTime())) return '—';
        // Use the regional style of the browser, like British dates for en-GB
        const locale = navigator.languages.find((locale) => baseLanguage(locale) === $language.value);
        return d.toLocaleString(locale ?? $language.value, DATE_FORMAT);
    }

    return { $language, setLanguage, t, errorText, formatDate };
}
