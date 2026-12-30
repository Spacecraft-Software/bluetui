;;; SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
;;; SPDX-License-Identifier: GPL-3.0-only
;;;
;;; GNU Guix package definition (The Steelbore Standard §5.5):
;;;   guix package -f packaging/guix.scm
;;; `tools/release.py` sets the hash.

(use-modules (guix packages)
             (guix download)
             (guix gexp)
             (guix build-system cargo)
             ((guix licenses) #:prefix license:)
             (gnu packages glib)
             (gnu packages pkg-config)
             (gnu packages texinfo))

(define-public bluetui
  (package
    (name "bluetui")
    (version "0.9.0")
    (source
     (origin
       (method url-fetch)
       (uri (string-append "https://github.com/Spacecraft-Software/bluetui"
                           "/releases/download/spacecraft-v" version
                           "/bluetui-" version ".tar.gz"))
       (sha256
        (base32 "098ihiwv3jz3p357amf7x3d654j9h3n0fnf2irmr5r1gzyg9xsnv"))))
    (build-system cargo-build-system)
    (arguments
     (list
      #:install-source? #f
      ;; In a workspace, Guix looks for a program in the first crate only.
      #:cargo-install-paths ''(".")
      ;; The archive contains every dependency.
      #:vendor-dir "vendor"
      #:phases
      #~(modify-phases %standard-phases
          (add-before 'build 'save-disk-space
            (lambda _
              (setenv "CARGO_PROFILE_DEV_DEBUG" "0")))
          (add-after 'install 'install-manual
            (lambda _
              (mkdir-p (string-append #$output "/share/info"))
              (invoke "makeinfo" "--no-split"
                      (string-append "--output=" #$output
                                     "/share/info/bluetui.info")
                      "doc/bluetui.texi"))))))
    (native-inputs (list pkg-config texinfo))
    (inputs (list dbus))
    (home-page "https://github.com/Spacecraft-Software/bluetui")
    (synopsis "Manage Bluetooth on Linux")
    (description
     "bluetui manages Bluetooth adapters and devices through BlueZ.  It has a
full-screen interface, an interactive command line, and single commands with
structured output for scripts.")
    (license license:gpl3)))

bluetui
