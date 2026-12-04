# Notifications

The authenticated application keeps its existing foreground notification inbox. Phase 4H adds an opt-in browser permission surface and authenticated push-subscription storage bound to the current device.

The service worker accepts only generic allow-listed kinds: completed, failed, approval and usage. It maps them to messages that contain no prompts, commands, source, paths, session identifiers, credentials or account data. Notification clicks open the same application origin and require ordinary authenticated review before any action.

Background delivery is experimental. No VAPID private key or sender is configured in this zero-cost direct deployment, and closed-PWA delivery on the physical iPhone has not been verified. Push endpoints are not fetched by the backend; only known browser push origins are accepted and subscriptions are removed on device revocation.
