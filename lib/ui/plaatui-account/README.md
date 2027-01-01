# plaatui-account

The account pages of the web apps that use the accounts of
[small-web-framework](../../net/small-web-framework): login with password or OIDC, password reset, account and
session settings and the admin users page, with the services behind them. The session is an HttpOnly cookie.

```tsx
import { configureAccount, accountTranslations } from 'plaatui-account';

export const { t, errorText, formatDate, setLanguage } = createI18n({
    en: { ...accountTranslations.en, ...en },
    nl: { ...accountTranslations.nl, ...nl },
});
configureAccount({ name: 'PlaatNotes', i18n: { t, errorText, formatDate } });
```

The pages have no layout, the app puts the settings and admin pages in its own layouts with its own sidebar.
