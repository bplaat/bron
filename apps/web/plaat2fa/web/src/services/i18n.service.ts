import { createI18n } from 'plaatui';
import { accountTranslations, configureAccount } from 'plaatui-account';
import en from '../i18n/en.json';
import nl from '../i18n/nl.json';

export const { $language, setLanguage, t, errorText, formatDate } = createI18n({
    en: { ...accountTranslations.en, ...en },
    nl: { ...accountTranslations.nl, ...nl },
});

configureAccount({
    name: 'Plaat2FA',
    i18n: { t, errorText, formatDate },
    // The Android app opens this link to collect a login that it started in the browser
    appLoginUrl: 'nl.bplaat.plaat2fa://oidc',
});
