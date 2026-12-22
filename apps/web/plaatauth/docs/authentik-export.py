# Copyright (c) 2026 Bastiaan van der Plaat
#
# SPDX-License-Identifier: MIT

# Exports the users, groups, TOTP devices and apps of Authentik for `plaatauth import-authentik`.
# Run it with: docker exec -i authentik-server ak shell < authentik-export.py
# The export contains password hashes, TOTP secrets and client secrets, it is written to
# /tmp/plaatauth-export.json in the container with mode 600.

import base64
import json
import os
from urllib.parse import urlparse

from authentik.core.models import Application, Group, User
from authentik.policies.models import PolicyBinding
from authentik.providers.oauth2.models import OAuth2Provider
from authentik.providers.proxy.models import ProxyProvider
from authentik.stages.authenticator_totp.models import TOTPDevice

OUTPUT_PATH = "/tmp/plaatauth-export.json"
SKIPPED_USERS = {"AnonymousUser", "akadmin"}


def read_icon(app):
    value = str(app.meta_icon or "")
    if not value or value.startswith("http"):
        return None
    for path in [value, f"/data/media/{value}", f"/data/media/public/{value}"]:
        if os.path.isfile(path):
            with open(path, "rb") as file:
                return base64.b64encode(file.read()).decode()
    print(f"Icon of {app.slug} not found: {value}")
    return None


users = []
for user in User.objects.filter(type="internal").exclude(username__in=SKIPPED_USERS):
    users.append(
        {
            "username": user.username,
            "email": user.email,
            "name": user.name,
            "password": user.password or "",
            "uid": user.uid,
            "active": user.is_active,
            "admin": user.is_superuser,
            "groups": [group.name for group in user.ak_groups.all()],
            "totp": [
                {"key": device.key, "digits": device.digits, "step": device.step, "last_t": device.last_t}
                for device in TOTPDevice.objects.filter(user=user, confirmed=True)
            ],
        }
    )

apps = []
for app in Application.objects.all():
    provider = app.provider
    entry = {
        "slug": app.slug,
        "name": app.name,
        "launch_url": app.get_launch_url() or app.meta_launch_url or None,
        "category": app.group or None,
        "icon": read_icon(app),
        "groups": [],
        "users": [],
    }
    bindings = PolicyBinding.objects.filter(target=app, enabled=True)
    # PlaatAuth gives access to any bound group or user, refuse rules that mean something else
    if app.policy_engine_mode == "all" and bindings.count() > 1:
        raise Exception(f"App {app.slug} needs all of its bindings to pass, only any is supported")
    for binding in bindings:
        if binding.negate:
            raise Exception(f"App {app.slug} has a negated binding, these are not supported")
        if binding.group:
            entry["groups"].append(binding.group.name)
        elif binding.user:
            entry["users"].append(binding.user.username)
        else:
            raise Exception(f"App {app.slug} has a policy binding, only group and user bindings are supported")
    proxy = ProxyProvider.objects.filter(pk=provider.pk).first() if provider else None
    oauth2 = OAuth2Provider.objects.filter(pk=provider.pk).first() if provider else None
    if proxy:
        entry["kind"] = "forward_auth"
        entry["host"] = urlparse(proxy.external_host).hostname
    elif oauth2:
        entry["kind"] = "oidc"
        entry["client_id"] = oauth2.client_id
        entry["client_secret"] = oauth2.client_secret if oauth2.client_type == "confidential" else None
        entry["redirect_uris"] = [uri.url for uri in oauth2.redirect_uris]
        entry["sub_mode"] = oauth2.sub_mode
    else:
        print(f"Skipping app {app.slug} without OAuth2 or proxy provider")
        continue
    apps.append(entry)

groups = [group.name for group in Group.objects.exclude(name__startswith="authentik ")]

fd = os.open(OUTPUT_PATH, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
with os.fdopen(fd, "w") as file:
    json.dump({"users": users, "groups": groups, "apps": apps}, file, indent=2)
print(f"Exported {len(users)} users, {len(groups)} groups and {len(apps)} apps to {OUTPUT_PATH}")
