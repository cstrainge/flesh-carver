# A Mac app to hand out

`./mac-app.sh` makes an app that is fine on your own Mac. Others only trust it with a signature
from someone Apple knows, and after Apple has looked it over. You set that up once:

1. Join the [Apple Developer Program](https://developer.apple.com/programs/).
2. Make a **Developer ID Application** certificate, in Xcode under *Settings*, *Accounts*,
   *Manage Certificates*. This shows its full name:

   ```sh
   security find-identity -v -p codesigning
   ```

3. Make an [app-specific password](https://support.apple.com/102654), and save it in your
   keychain as `notary`. It asks for the password, so that it does not end up in your shell's
   history:

   ```sh
   xcrun notarytool store-credentials notary --apple-id YOU@EXAMPLE.COM --team-id TEAMID
   ```

From then on this signs the app, has Apple check it, and also makes `target/flesh-carver-VERSION.zip`
to hand out:

```sh
SIGN_AS="Developer ID Application: YOUR NAME (TEAMID)" NOTARY_PROFILE=notary ./mac-app.sh
```

Neither the certificate nor the password belongs in this repository. For another program, change
the names at the top of the script.

The [commands for a build](command-line.md) work from inside the app as well. Use an alias, not
a link, or it does not find its starter models and parts:

```sh
alias flesh-carver='"/Applications/Flesh Carver.app/Contents/MacOS/flesh-carver"'
```
