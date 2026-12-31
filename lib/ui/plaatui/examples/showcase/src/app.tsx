/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import {
    AccountIcon,
    Avatar,
    Badge,
    Button,
    Card,
    CardDescription,
    CardTitle,
    CheckIcon,
    Chip,
    ChipGroup,
    CogIcon,
    ConfirmDialog,
    ContentSaveIcon,
    DangerButton,
    DangerTextButton,
    DeleteOutlineIcon,
    Dialog,
    DropdownDivider,
    DropdownItem,
    EmptyState,
    Fab,
    Form,
    FormActions,
    FormCheckbox,
    FormField,
    FormFooter,
    FormInput,
    FormMessage,
    FormRow,
    FormSelect,
    FormTextarea,
    IconButton,
    IconText,
    LoadingText,
    LoginIcon,
    LoginLayout,
    LogoutIcon,
    MagnifyIcon,
    nameInitials,
    Navbar,
    NavbarBrand,
    NavbarSearch,
    NavbarSpacer,
    NavbarUserMenu,
    NotFoundPage,
    Page,
    PageTitle,
    PencilIcon,
    PlusIcon,
    ProgressRing,
    SearchInput,
    SecondaryButton,
    SectionLabel,
    showToast,
    SidebarLayout,
    SidebarLink,
    SmallIconButton,
    Table,
    TextButton,
    Toaster,
} from 'plaatui';
import { type ComponentChildren } from 'preact';
import { useEffect, useState } from 'preact/hooks';
import { iconCatalog, iconEntries, type IconType } from './icon-catalog.ts';

function renderIcon(type: IconType, className: string) {
    const IconComponent = iconCatalog[type];
    return <IconComponent class={className} />;
}

const BRAND_IMAGE =
    "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='%23facc15'%3E%3Crect width='24' height='24' rx='6'/%3E%3C/svg%3E";

// Items for the standalone sidebar example.
const SIDEBAR_DEMO: { id: string; label: string; icon: IconType }[] = [
    { id: 'home', label: 'Home', icon: 'note-text' },
    { id: 'archive', label: 'Archive', icon: 'package-down' },
    { id: 'account', label: 'Account', icon: 'account' },
    { id: 'settings', label: 'Settings', icon: 'cog' },
];

// Theme color tokens shown as swatches (they adapt to light/dark).
const COLOR_TOKENS = [
    '--color-background',
    '--color-surface',
    '--color-surface-2',
    '--color-hover',
    '--color-border',
    '--color-text',
    '--color-text-muted',
    '--color-text-soft',
    '--color-text-subtle',
    '--color-accent-background',
    '--color-accent-text',
    '--color-badge-background',
    '--color-danger',
    '--color-success',
    '--color-link',
];

interface SectionDef {
    id: string;
    label: string;
    icon: IconType;
    description: string;
    render: () => ComponentChildren;
}

function Section({
    id,
    title,
    description,
    children,
}: {
    id: string;
    title: string;
    description: string;
    children: ComponentChildren;
}) {
    return (
        <section id={id} class="showcase-section">
            <h2 class="showcase-section-title">{title}</h2>
            <p class="showcase-section-desc">{description}</p>
            <Card>{children}</Card>
        </section>
    );
}

const THEME_KEY = 'plaatui-showcase-theme';

export function App() {
    const [dark, setDark] = useState(() => {
        const saved = localStorage.getItem(THEME_KEY);
        if (saved === 'dark') return true;
        if (saved === 'light') return false;
        return window.matchMedia('(prefers-color-scheme: dark)').matches;
    });
    const toggleTheme = () => {
        setDark((d) => {
            const next = !d;
            localStorage.setItem(THEME_KEY, next ? 'dark' : 'light');
            return next;
        });
    };
    const [query, setQuery] = useState('');
    const [active, setActive] = useState('colors');

    // Per-demo interactive state.
    const [text, setText] = useState('');
    const [select, setSelect] = useState('note-text');
    const [demoSearch, setDemoSearch] = useState('');
    const [dialogOpen, setDialogOpen] = useState(false);
    const [formDialogOpen, setFormDialogOpen] = useState(false);
    const [confirmOpen, setConfirmOpen] = useState(false);
    const [navSearch, setNavSearch] = useState('');
    const [sidebarActive, setSidebarActive] = useState('home');
    const [chip, setChip] = useState('all');

    useEffect(() => {
        document.documentElement.classList.toggle('dark', dark);
    }, [dark]);

    const sections: SectionDef[] = [
        {
            id: 'colors',
            label: 'Colors',
            icon: 'palette-swatch',
            description: 'Theme color tokens - they adapt to light and dark mode.',
            render: () => (
                <div class="showcase-swatches">
                    {COLOR_TOKENS.map((token) => (
                        <div key={token} class="showcase-swatch">
                            <div class="showcase-swatch-box" style={`background-color: var(${token})`} />
                            <span>{token}</span>
                        </div>
                    ))}
                </div>
            ),
        },
        {
            id: 'typography',
            label: 'Typography',
            icon: 'format-letter-case',
            description: 'The sans-serif UI font and the monospace font.',
            render: () => (
                <div class="showcase-stack">
                    <div>
                        <p class="showcase-type-label">Sans-serif · --font-sans-serif</p>
                        <p class="showcase-type-sans">The quick brown fox jumps over the lazy dog</p>
                        <p class="showcase-type-sans is-bold">AaBbCcDdEe 0123456789</p>
                    </div>
                    <div>
                        <p class="showcase-type-label">Monospace · --font-monospace</p>
                        <p class="showcase-type-mono">const answer = 42; // the quick brown fox</p>
                    </div>
                </div>
            ),
        },
        {
            id: 'buttons',
            label: 'Buttons',
            icon: 'button-cursor',
            description: 'Primary, secondary, danger and icon button variants.',
            render: () => (
                <>
                    <div class="showcase-row">
                        <Button>Primary</Button>
                        <SecondaryButton>Secondary</SecondaryButton>
                        <DangerButton>Danger</DangerButton>
                        <Button disabled>Disabled</Button>
                    </div>
                    <div class="showcase-row" style="margin-top: 1rem;">
                        <Button>
                            <ContentSaveIcon class="is-sm" />
                            With icon
                        </Button>
                        <IconButton title="Edit">
                            <PencilIcon class="is-md" />
                        </IconButton>
                        <SmallIconButton title="Delete">
                            <DeleteOutlineIcon class="is-sm" />
                        </SmallIconButton>
                    </div>
                    <div class="showcase-row" style="margin-top: 1rem;">
                        <TextButton>Text button</TextButton>
                        <DangerTextButton>
                            <DeleteOutlineIcon class="is-sm" />
                            Danger text
                        </DangerTextButton>
                    </div>
                </>
            ),
        },
        {
            id: 'badges',
            label: 'Badges',
            icon: 'tag-outline',
            description: 'Small status labels, default and accent.',
            render: () => (
                <div class="showcase-row">
                    <Badge>Default</Badge>
                    <Badge accent>Accent</Badge>
                </div>
            ),
        },
        {
            id: 'chips',
            label: 'Chips',
            icon: 'folder-outline',
            description: 'A group of toggle buttons, e.g. to filter a list.',
            render: () => (
                <ChipGroup>
                    {['all', 'work', 'personal'].map((name) => (
                        <Chip key={name} active={chip === name} onClick={() => setChip(name)}>
                            {name[0].toUpperCase() + name.slice(1)}
                        </Chip>
                    ))}
                </ChipGroup>
            ),
        },
        {
            id: 'progress',
            label: 'Progress',
            icon: 'progress-clock',
            description: 'A progress ring, e.g. for a countdown, with a warning state.',
            render: () => (
                <div class="showcase-row">
                    <ProgressRing value={1} />
                    <ProgressRing value={0.66} />
                    <ProgressRing value={0.33} />
                    <ProgressRing value={0.1} warning />
                </div>
            ),
        },
        {
            id: 'toasts',
            label: 'Toasts',
            icon: 'check-circle',
            description: 'Short messages at the bottom of the window, a Toaster is rendered once.',
            render: () => (
                <div class="showcase-row">
                    <Button onClick={() => showToast('Copied to clipboard')}>Show toast</Button>
                    <DangerButton onClick={() => showToast('Something went wrong', { error: true })}>
                        Show error toast
                    </DangerButton>
                    <Button
                        onClick={() =>
                            showToast('Note archived', {
                                action: { label: 'Undo', onClick: () => showToast('Archive undone') },
                            })
                        }
                    >
                        Show toast with action
                    </Button>
                </div>
            ),
        },
        {
            id: 'inputs',
            label: 'Inputs',
            icon: 'form-textbox',
            description: 'Text, search, select and checkbox controls.',
            render: () => (
                <div class="showcase-stack">
                    <FormInput
                        type="text"
                        value={text}
                        placeholder="Type something…"
                        onInput={(e) => setText((e.target as HTMLInputElement).value)}
                    />
                    <SearchInput
                        value={demoSearch}
                        onInput={setDemoSearch}
                        onClear={() => setDemoSearch('')}
                        clearLabel="Clear search"
                        placeholder="Search…"
                    />
                    <FormSelect value={select} onChange={(e) => setSelect((e.target as HTMLSelectElement).value)}>
                        <option value="note-text">Note</option>
                        <option value="account">Account</option>
                        <option value="cog">Settings</option>
                    </FormSelect>
                    <FormTextarea placeholder="Multiple lines of text…" />
                    <FormCheckbox label="Enable notifications" />
                </div>
            ),
        },
        {
            id: 'forms',
            label: 'Forms',
            icon: 'clipboard-text-outline',
            description: 'Labeled inputs, selects, checkboxes, validation, messages and action rows.',
            render: () => (
                <Form class="showcase-stack" onSubmit={(e) => e.preventDefault()}>
                    <FormRow>
                        <FormField id="email" label="Email address">
                            <FormInput id="email" type="email" placeholder="you@example.com" />
                        </FormField>
                        <FormField id="password" label="Password" error="Password is too short">
                            <FormInput id="password" type="password" value="123" />
                        </FormField>
                    </FormRow>
                    <FormField id="role" label="Role">
                        <FormSelect id="role" defaultValue="editor">
                            <option value="viewer">Viewer</option>
                            <option value="editor">Editor</option>
                            <option value="admin">Administrator</option>
                        </FormSelect>
                    </FormField>
                    <FormCheckbox name="updates" label="Email me about product updates" defaultChecked />
                    <FormFooter>
                        <div>
                            <FormMessage type="success" message="Your changes have been saved." />
                            <FormMessage type="error" message="Something went wrong." />
                        </div>
                        <FormActions flush>
                            <SecondaryButton>Cancel</SecondaryButton>
                            <Button type="submit">
                                <IconText>
                                    <ContentSaveIcon class="is-sm" />
                                    Save
                                </IconText>
                            </Button>
                        </FormActions>
                    </FormFooter>
                </Form>
            ),
        },
        {
            id: 'cards',
            label: 'Cards',
            icon: 'card-text-outline',
            description: 'A padded surface with reusable title and description styles.',
            render: () => (
                <div class="showcase-stack">
                    <Card>
                        <CardTitle tight>Card title</CardTitle>
                        <CardDescription>Cards group related content on a raised surface.</CardDescription>
                    </Card>
                </div>
            ),
        },
        {
            id: 'table',
            label: 'Table',
            icon: 'table',
            description: 'A data table with responsive columns and row actions.',
            render: () => (
                <Table>
                    <thead>
                        <tr>
                            <th>Name</th>
                            <th class="col-hide-sm">Email</th>
                            <th class="cell-actions">Actions</th>
                        </tr>
                    </thead>
                    <tbody>
                        {[
                            { name: 'Alice Appel', email: 'alice@example.com', admin: true },
                            { name: 'Bob Bakker', email: 'bob@example.com', admin: false },
                            { name: 'Carol Croket', email: 'carol@example.com', admin: false },
                        ].map((row) => (
                            <tr key={row.email}>
                                <td>
                                    <div class="cell-name">
                                        <Avatar>{nameInitials(row.name)}</Avatar>
                                        <span class="cell-name-text">{row.name}</span>
                                        {row.admin && <Badge accent>Admin</Badge>}
                                    </div>
                                </td>
                                <td class="col-hide-sm has-text-muted">{row.email}</td>
                                <td>
                                    <div class="table-actions">
                                        <SmallIconButton title="Edit">
                                            <PencilIcon class="is-sm" />
                                        </SmallIconButton>
                                        <SmallIconButton title="Delete" class="hover-danger">
                                            <DeleteOutlineIcon class="is-sm" />
                                        </SmallIconButton>
                                    </div>
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </Table>
            ),
        },
        {
            id: 'dialogs',
            label: 'Dialogs',
            icon: 'message-text-outline',
            description: 'Plain, form and type-to-confirm destructive dialogs.',
            render: () => (
                <div class="showcase-row">
                    <Button onClick={() => setDialogOpen(true)}>Open dialog</Button>
                    <SecondaryButton onClick={() => setFormDialogOpen(true)}>
                        <PencilIcon class="is-sm" />
                        Open form dialog
                    </SecondaryButton>
                    <DangerButton onClick={() => setConfirmOpen(true)}>
                        <DeleteOutlineIcon class="is-sm" />
                        Delete item
                    </DangerButton>
                </div>
            ),
        },
        {
            id: 'empty-state',
            label: 'Empty state',
            icon: 'tray',
            description: 'A centered placeholder shown when there is no content.',
            render: () => (
                <div class="showcase-empty-demo">
                    <EmptyState icon={<MagnifyIcon class="is-huge" />} message="No results found" />
                </div>
            ),
        },
        {
            id: 'loading',
            label: 'Loading',
            icon: 'progress-clock',
            description: 'A centered loading-text placeholder.',
            render: () => <LoadingText>Loading notes…</LoadingText>,
        },
        {
            id: 'fab',
            label: 'FAB',
            icon: 'plus-circle',
            description: 'A floating action button, normally fixed to the corner of the screen.',
            render: () => (
                <div class="showcase-fab-demo">
                    <Fab title="Create">
                        <PlusIcon class="is-xl" />
                    </Fab>
                </div>
            ),
        },
        {
            id: 'icons',
            label: 'Icons',
            icon: 'material-design',
            description: 'All Material Design icons bundled with PlaatUI.',
            render: () => (
                <div class="showcase-icons">
                    {iconEntries.map(([name, CatalogIcon]) => (
                        <div key={name} class="showcase-icon">
                            <CatalogIcon class="is-lg" />
                            <span>{name}</span>
                        </div>
                    ))}
                </div>
            ),
        },
        {
            id: 'navbar',
            label: 'Navbar & menu',
            icon: 'page-layout-header',
            description: 'A real navbar with brand, centered search and a working user dropdown.',
            render: () => (
                <div class="showcase-navbar-demo">
                    <Navbar>
                        <NavbarBrand image={BRAND_IMAGE} name="PlaatUI" href="#navbar" />
                        <NavbarSpacer />
                        <NavbarSearch>
                            <SearchInput
                                value={navSearch}
                                onInput={setNavSearch}
                                onClear={() => setNavSearch('')}
                                clearLabel="Clear search"
                                placeholder="Search…"
                            />
                        </NavbarSearch>
                        <NavbarUserMenu name="Bastiaan" initials="BP">
                            <DropdownItem>
                                <AccountIcon class="is-sm" />
                                Profile
                            </DropdownItem>
                            <DropdownItem>
                                <CogIcon class="is-sm" />
                                Settings
                            </DropdownItem>
                            <DropdownDivider />
                            <DropdownItem>
                                <LogoutIcon class="is-sm" />
                                Logout
                            </DropdownItem>
                        </NavbarUserMenu>
                    </Navbar>
                </div>
            ),
        },
        {
            id: 'sidebar',
            label: 'Sidebar',
            icon: 'page-layout-sidebar-left',
            description: 'The SidebarLink navigation - also the live shell of this page. Click an item below.',
            render: () => (
                <div class="showcase-sidebar-demo">
                    <aside class="sidebar">
                        <nav class="sidebar-nav">
                            {SIDEBAR_DEMO.map((item) => (
                                <SidebarLink
                                    key={item.id}
                                    href="#sidebar"
                                    label={item.label}
                                    icon={iconCatalog[item.icon]}
                                    active={sidebarActive === item.id}
                                    onClick={(e) => {
                                        e.preventDefault();
                                        setSidebarActive(item.id);
                                    }}
                                />
                            ))}
                        </nav>
                    </aside>
                    <div class="showcase-sidebar-demo-content">
                        <SectionLabel>Selected</SectionLabel>
                        <p>{SIDEBAR_DEMO.find((item) => item.id === sidebarActive)?.label}</p>
                    </div>
                </div>
            ),
        },
        {
            id: 'pages',
            label: 'Login & not found',
            icon: 'account',
            description: 'Full page layouts for the login pages and unknown paths of an app.',
            render: () => (
                <div class="showcase-pages-demo">
                    <LoginLayout
                        image={BRAND_IMAGE}
                        name="PlaatUI"
                        tagline="Sign in to your account"
                        footer="Made with PlaatUI"
                    >
                        <FormActions flush>
                            <a class="form-link" href="#">
                                Forgot password?
                            </a>
                            <Button>
                                <IconText>
                                    <LoginIcon class="is-sm" />
                                    Sign in
                                </IconText>
                            </Button>
                        </FormActions>
                    </LoginLayout>
                    <NotFoundPage
                        message="This page doesn't exist."
                        homeLabel="Go home"
                        onHome={() => setActive('pages')}
                    />
                </div>
            ),
        },
    ];

    const q = query.trim().toLowerCase();
    const visible = sections.filter((s) => q === '' || `${s.label} ${s.description} ${s.id}`.toLowerCase().includes(q));

    const navbar = (
        <Navbar>
            <NavbarBrand image={BRAND_IMAGE} name="PlaatUI" href="#" />
            <NavbarSpacer />
            <NavbarSearch>
                <SearchInput
                    value={query}
                    onInput={setQuery}
                    onClear={() => setQuery('')}
                    clearLabel="Clear search"
                    placeholder="Search components…"
                />
            </NavbarSearch>
            <IconButton onClick={toggleTheme} title="Toggle theme">
                {renderIcon(dark ? 'weather-night' : 'weather-sunny', 'is-md')}
            </IconButton>
            <NavbarUserMenu name="Bastiaan" initials="BP">
                <DropdownItem>
                    <AccountIcon class="is-sm" />
                    Profile
                </DropdownItem>
                <DropdownItem>
                    <CogIcon class="is-sm" />
                    Settings
                </DropdownItem>
                <DropdownDivider />
                <DropdownItem>
                    <LogoutIcon class="is-sm" />
                    Logout
                </DropdownItem>
            </NavbarUserMenu>
        </Navbar>
    );

    const sidebar = visible.map((s) => (
        <SidebarLink
            key={s.id}
            href={`#${s.id}`}
            label={s.label}
            icon={iconCatalog[s.icon]}
            active={active === s.id}
            onClick={() => setActive(s.id)}
        />
    ));

    return (
        <SidebarLayout navbar={navbar} sidebar={sidebar} version={__APP_VERSION__}>
            <Page>
                <PageTitle>PlaatUI component showcase</PageTitle>

                {visible.length === 0 ? (
                    <EmptyState icon={<MagnifyIcon class="is-huge" />} message={`No components match "${query}"`} />
                ) : (
                    visible.map((s) => (
                        <Section key={s.id} id={s.id} title={s.label} description={s.description}>
                            {s.render()}
                        </Section>
                    ))
                )}
            </Page>

            {dialogOpen && (
                <Dialog title="Example dialog" onClose={() => setDialogOpen(false)}>
                    <p class="modal-text">
                        This is a basic modal dialog. Press escape, click the backdrop or the close button to dismiss
                        it.
                    </p>
                    <FormActions flush>
                        <Button onClick={() => setDialogOpen(false)}>
                            <IconText>
                                <CheckIcon class="is-sm" />
                                Got it
                            </IconText>
                        </Button>
                    </FormActions>
                </Dialog>
            )}
            {formDialogOpen && (
                <Dialog title="Create note" onClose={() => setFormDialogOpen(false)}>
                    <Form
                        onSubmit={(event) => {
                            event.preventDefault();
                            setFormDialogOpen(false);
                        }}
                    >
                        <FormField id="dialog-title" label="Title">
                            <FormInput id="dialog-title" type="text" placeholder="My note" />
                        </FormField>
                        <FormField id="dialog-tag" label="Tag">
                            <FormSelect id="dialog-tag">
                                <option>Personal</option>
                                <option>Work</option>
                                <option>Ideas</option>
                            </FormSelect>
                        </FormField>
                        <FormActions flush>
                            <SecondaryButton type="button" onClick={() => setFormDialogOpen(false)}>
                                Cancel
                            </SecondaryButton>
                            <Button type="submit">
                                <ContentSaveIcon class="is-sm" />
                                Save
                            </Button>
                        </FormActions>
                    </Form>
                </Dialog>
            )}
            {confirmOpen && (
                <ConfirmDialog
                    title="Delete item"
                    message="This action cannot be undone. Type the name to confirm."
                    confirmLabel="Delete"
                    cancelLabel="Cancel"
                    confirmText="my-item"
                    typeToConfirmLabel={(name) => `Type "${name}" to confirm`}
                    onConfirm={() => setConfirmOpen(false)}
                    onClose={() => setConfirmOpen(false)}
                />
            )}
            <Toaster />
        </SidebarLayout>
    );
}
