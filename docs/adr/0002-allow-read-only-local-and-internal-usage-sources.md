# Allow read-only local and internal usage sources

Provider integrations will prefer documented official APIs, but Coding Plan usage may also be read from user-authorized local CLI credentials, access tokens, browser sessions, and read-only internal endpoints when no public API exists. The application will not store account passwords, bypass verification challenges, or circumvent provider security controls; integrations using non-public sources must be labeled accordingly and may temporarily become unavailable when providers change their interfaces.
