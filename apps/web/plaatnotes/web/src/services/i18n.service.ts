import { createI18n } from 'plaatui';
import { accountTranslations, configureAccount } from 'plaatui-account';
import en from '../i18n/en.json';
import nl from '../i18n/nl.json';

export const { $language, setLanguage, t, errorText, formatDate } = createI18n({
    en: { ...accountTranslations.en, ...en },
    nl: { ...accountTranslations.nl, ...nl },
});

configureAccount({
    name: 'PlaatNotes',
    i18n: { t, errorText, formatDate },
});
