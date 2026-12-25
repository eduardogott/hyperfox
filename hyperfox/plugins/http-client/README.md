# HTTP Client

Sends HTTP requests and shows the responses. Opens instead of
[Hoppscotch](https://hoppscotch.io), an open source web application for the same
job. It is an independent program and contains none of Hoppscotch's code.

It has methods, headers, a text body, optional redirects, cancellation, indented
JSON and saved requests. It doesn't have environments, scripts, GraphQL, WebSocket,
collections, accounts or import from Hoppscotch. For those, use "Open original
website".

- Requests come from the computer itself, so CORS doesn't apply and `localhost` works.
- TLS certificates are checked with the operating system's trust store. There is no way
  to turn that off.
- Proxy settings, the browser's cookies and its sign-ins aren't used.
- Saved requests, including any credentials in them, are stored unencrypted in
  `native-plugins/org.hyperfox.http-client/requests.json` in the browser's profile,
  readable only by the user. Nothing else is kept.
- Responses over 32 MB and requests over 60 seconds fail.
