# Changelog

## [0.8.1](https://github.com/keonik/eel/compare/v0.8.0...v0.8.1) (2027-01-01)


### Bug Fixes

* accept every diagram header Mermaid 13 accepts ([#44](https://github.com/keonik/eel/issues/44)) ([3390a31](https://github.com/keonik/eel/commit/3390a3176dc2f9e7695569877c528f0ab630c1f7))

## [0.8.0](https://github.com/keonik/eel/compare/v0.7.0...v0.8.0) (2026-12-26)


### Features

* draw GraphQL schemas ([#31](https://github.com/keonik/eel/issues/31)) ([5ea1608](https://github.com/keonik/eel/commit/5ea160871d3d26ad3366a20f90169b6826ab384c))
* draw Graphviz DOT graphs ([#30](https://github.com/keonik/eel/issues/30)) ([1b211c8](https://github.com/keonik/eel/commit/1b211c82cc6cedd5ee1c997a9f3d7df46ba4dfed))
* read DBML schemas as ER diagrams ([#27](https://github.com/keonik/eel/issues/27)) ([309edff](https://github.com/keonik/eel/commit/309edff9858dc0158dd31a288ca962ba7bb69582))


### Bug Fixes

* declare the DBML parser's Apache-2.0 licence and ship it with releases ([#33](https://github.com/keonik/eel/issues/33)) ([b471bed](https://github.com/keonik/eel/commit/b471bed7c0be0c401ac5c3044a386cd7a0d1426f))
* refuse DBML architecture diagrams instead of misreading them ([#34](https://github.com/keonik/eel/issues/34)) ([cccb0a5](https://github.com/keonik/eel/commit/cccb0a58e97d8228f9385f7b0b8d3e8acff746be))

## [0.7.0](https://github.com/keonik/eel/compare/v0.6.0...v0.7.0) (2026-12-25)


### Features

* draw ER diagrams from SQL schema files ([#22](https://github.com/keonik/eel/issues/22)) ([d8a37dc](https://github.com/keonik/eel/commit/d8a37dc5f2b1d40b6d98390c3cde14f87de1231f))
* draw the schema a folder of SQL migrations ends at ([#24](https://github.com/keonik/eel/issues/24)) ([6882adf](https://github.com/keonik/eel/commit/6882adfa26e1c602119f04194a352d3d4f63cc5a))

## [0.6.0](https://github.com/keonik/eel/compare/v0.5.0...v0.6.0) (2026-12-18)


### ⚠ BREAKING CHANGES

* remove the Prisma generator mode, eel is a diagram engine ([#18](https://github.com/keonik/eel/issues/18))

### Features

* free static playground with drag-to-move, shareable links and exports ([#16](https://github.com/keonik/eel/issues/16)) ([89bdabc](https://github.com/keonik/eel/commit/89bdabcb74604542bcc04b41990fa17a64ec678f))
* re-route flowchart, class and state edges from moved node positions ([#12](https://github.com/keonik/eel/issues/12)) ([2820060](https://github.com/keonik/eel/commit/2820060c10f0d08370a93f8eb73be0f90a4286b9))
* remove the Prisma generator mode, eel is a diagram engine ([#18](https://github.com/keonik/eel/issues/18)) ([2f11a67](https://github.com/keonik/eel/commit/2f11a67b2a5dd2fb6d9a6b045fd766da8e51ca0a))
* reshape and retype connection lines in the playground ([#17](https://github.com/keonik/eel/issues/17)) ([102ee48](https://github.com/keonik/eel/commit/102ee48a4e39131497c2626e90f75f93157c82b4))


### Bug Fixes

* route class and state edges like flowcharts after a drag, and check them ([#15](https://github.com/keonik/eel/issues/15)) ([f59c06c](https://github.com/keonik/eel/commit/f59c06ce044eb9aa078f0cfcb202271475217861))
* route pinned edges in the layout's own style, with spread ports and routing metrics ([#14](https://github.com/keonik/eel/issues/14)) ([c655884](https://github.com/keonik/eel/commit/c655884b4a423a16db6122a6723b3a787b2e35bc))

## [0.5.0](https://github.com/keonik/eel/compare/v0.4.0...v0.5.0) (2026-12-17)


### Features

* add editable .excalidraw.svg output ([#5](https://github.com/keonik/eel/issues/5)) ([ba5a217](https://github.com/keonik/eel/commit/ba5a217ae416190553dbb93b1522a4d478998ec5))
* WebAssembly build with render_svg / to_excalidraw / to_excalidraw_svg ([#10](https://github.com/keonik/eel/issues/10)) ([02f9eeb](https://github.com/keonik/eel/commit/02f9eebdb51bcaca93430cdc06dad4716fc7fd50))


### Bug Fixes

* **ci:** publish to npm with a clean OIDC setup and a normalized repository field ([#9](https://github.com/keonik/eel/issues/9)) ([1492b0a](https://github.com/keonik/eel/commit/1492b0af9fca9d069acdc180c3784d8835cbe5e8))
* lay out small ER diagrams without cramping ([#6](https://github.com/keonik/eel/issues/6)) ([ba5a217](https://github.com/keonik/eel/commit/ba5a217ae416190553dbb93b1522a4d478998ec5))
