/*
 * Copyright (c) 2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useLocation, useRoute } from 'wouter-preact';
import { SidebarLink, type SidebarLinkProps } from './components/sidebar.tsx';

export type RouteSidebarLinkProps = Pick<SidebarLinkProps, 'href' | 'label' | 'icon'> & { href: string };

// A sidebar link that is active on its route and navigates without loading the page
export function RouteSidebarLink(props: RouteSidebarLinkProps) {
    const [active] = useRoute(props.href);
    const [, navigate] = useLocation();
    return (
        <SidebarLink
            {...props}
            active={active}
            onClick={(event) => {
                event.preventDefault();
                navigate(props.href);
            }}
        />
    );
}
