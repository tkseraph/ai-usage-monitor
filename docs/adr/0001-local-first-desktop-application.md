# Use a local-first desktop application

The product will run as a single-user desktop application rather than a hosted web service. Coding-plan monitoring may require local CLI credentials, browser sessions, or provider tokens, so keeping credentials on the user's machine reduces exposure; closing the window may leave the application running in the system tray for scheduled refreshes, while refreshes are not expected to continue after the computer shuts down or the application fully exits.
