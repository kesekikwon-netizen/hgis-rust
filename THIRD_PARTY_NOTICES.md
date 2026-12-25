# 제3자 고지 (ka-hgis)

이 앱은 OSGeo4W `qgis-dev`의 `qgis_core` / `qgis_gui`에 링크한다(Architecture B).  
앱 자체는 GNU GPLv2 이상이다. 짧은 고지는 `LICENSE`, **GPL v2 전문은 `COPYING`**(QGIS SDK `apps/qgis-dev/doc/LICENSE` 원문 그대로)이다. 아래는 **배포 시 같이 두는** 의존 고지다. 전문은 공식 URL과 포터블 `licenses/`를 본다.

측정 시점 2026-09-20. 이 PC 핀: `VERSION_QGIS_PIN.txt` — QGIS 4.3.0-Master, Qt 6.11.1 (OSGeo4W).  
오늘 공식 페이지: [QGIS GPL v2+·Qt 링크 예외](https://qgis.org/license/), [Qt 6.11 라이선스](https://doc.qt.io/qt-6/licensing.html), [Qt WebEngine](https://doc.qt.io/qt-6/qtwebengine-licensing.html), [GDAL MIT](https://gdal.org/en/stable/license.html), [PROJ MIT · contributors (2026)](https://proj.org/en/stable/about.html), [SQLite public domain](https://www.sqlite.org/copyright.html). API 키·계정은 이 파일에 없다.

## 앱이 링크하는 핵심

| 구성 | 라이선스 | 공식 근거 |
| --- | --- | --- |
| QGIS | GNU GPL v2 이상. Qt 링크 예외 | https://www.qgis.org/license/ |
| Qt 6 | LGPLv3 / GPLv2 / GPLv3 (모듈별). 상용 옵션 별도 | https://doc.qt.io/qt-6/licensing.html |
| Qt WebEngine / Chromium | Qt 쪽 LGPLv3 또는 GPLv2/3. Chromium은 구성 요소별(가장 제한적 LGPLv2.1) | https://doc.qt.io/qt-6/qtwebengine-licensing.html |
| GDAL/OGR | 대체로 MIT. 일부 파일 BSD 등. 빌드 의존에 따라 더 제한될 수 있음 | https://gdal.org/en/stable/license.html |
| PROJ | MIT (X/MIT). 인용: PROJ contributors (2026) | https://proj.org/en/stable/about.html |
| GEOS | LGPLv2.1 | 스플래시·정보 창 고지. https://libgeos.org/ |
| SQLite | Public domain | https://www.sqlite.org/copyright.html |
| Lucide 1.49.0 | ISC. Feather에서 온 일부 아이콘은 MIT. 전문은 `data/icons/lucide/LICENSE-lucide.txt` | https://github.com/lucide-icons/lucide |

Qt 제3자 구성 목록: https://doc.qt.io/QT-6/licenses-used-in-qt.html  
OSGeo4W에서 복사한 QGIS `LICENSE`/`AUTHORS`는 포터블 `licenses/QGIS-*`.

## Rust 앱(hgis-rust) 엔진 — `crates/strata-engine`

Rust 판은 QGIS 나 OSGeo4W DLL 묶음을 링크하지 않는다. 네이티브 라이브러리와 자료 현황(측정 2026-11-14, 판은 `crates/strata-engine/Cargo.toml` 에 고정):

| 라이브러리 | 판 | 라이선스 | 정적 / DLL | 배포 여부 | 공식 근거·출처 |
| --- | --- | --- | --- | --- | --- |
| GDAL/OGR (`gdal-src` `0.3.0+3.12.1` 소스 빌드: 드라이버 `ESRI Shapefile`·`GPKG`/`SQLite`·`DXF`·`HFA`(국토지리정보원 공개DEM `.img`, 2026-11-15)·`GTiff`(사용자가 고른 DEM `.tif`, 2026-11-15), `GDAL_USE_GEOS=OFF`, 외부 의존 없음) | 3.12.1 | 본체(`gcore`, `ogr`, `port`, `alg`, `gnm`, `appslib`, `ogr_Shape`, `ogr_GeoPackage`, `ogr_SQLite`, `ogr_DXF`, `gdal_HFA`, `gdal_GTIFF`, `gdal_MEM`, `gdal_vrt`): **MIT/X**. `gdal-src` 안 `source/LICENSE.TXT` 중 이 빌드에 실제로 컴파일되는 제3자 코드: `port/cpl_float.cpp`(**BSD-3-Clause**, Industrial Light & Magic), `port/cpl_minizip*`(**Info-ZIP**), `alg/thinplatespline.cpp`(**SunSoft** 허용 고지, Sun Microsystems), `ogr/ogrsf_frmts/dxf/intronurbs.cpp`(**BSD-3-Clause**, David F. Rogers, DXF 드라이버), `alg/internal_libqhull`(`alg/libqhull`, **Qhull** 라이선스, C.B. Barber & The Geometry Center) — 비활성 드라이버(`hdf4`, `pcraster`, `grib`, `pdf`, `mrf`, `flatgeobuf`) 코드는 컴파일되지 않음. `GDAL_USE_INTERNAL_LIBS=ON` 으로 함께 정적 컴파일되는 내장 라이브러리: `ogr/ogrsf_frmts/shape/shapelib`(Shapelib 1.6, `MIT OR LGPL-2.0-or-later` 중 **MIT**), `ogr/ogrsf_frmts/geojson/libjson`(json-c, **MIT**), `frmts/zlib`·`contrib/infback9`(zlib 1.3.1, **zlib**), `frmts/png/libpng`(libpng 1.6.43, **libpng v2**), `frmts/jpeg/libjpeg`·`libjpeg12`(**IJG**), `frmts/gtiff/libtiff`(**libtiff** BSD 계열), `frmts/gtiff/libgeotiff`(**MIT/X** 계열), `third_party/LercLib`(Esri LERC, **Apache-2.0**), 머리말 전용 `third_party/fast_float`(**Apache-2.0 OR MIT OR BSL-1.0**)·`third_party/libdivide`(**BSL-1.0 OR zlib**) | 정적 | 앱 동봉 (`ka-hgis.exe` 안에 포함: `strata-app` 이 지시 REF-VEC1, 2026-11-15 부터 `gdal` 기능을 켠다) | https://gdal.org/en/stable/license.html · `gdal-src` `source/LICENSE.TXT` |
| PROJ 9.8.1 `proj.db` (`crates/strata-engine/data/proj-9.8.1/proj.db`, 제출 SHP `.prj` 기준 자료) | PROJ 9.8.1 · EPSG Dataset v12.029 | PROJ 자료: **MIT**; **EPSG Geodetic Parameter Dataset v12.029**: EPSG 이용 약관(무료 사용·재배포, 출처 「EPSG Geodetic Parameter Dataset, IOGP」 표기, 자료를 고쳐 EPSG 이름으로 내지 않음) | 정적 내장 자료 (`include_bytes!`, 첫 사용 시 `proj.db` 로 기록; DLL 아님) | 저장소 동봉 · 앱 동봉 (`ka-hgis.exe` 안에 포함: `gdal` 기능과 함께, 지시 REF-VEC1, 2026-11-15 부터) | https://proj.org/en/stable/about.html · https://epsg.org/terms-of-use.html · 출처 OSGeo4W `proj-runtime-data-9.8.1-1.tar.bz2` (sha256 `599b2307ed72001ab1b28b9cf4ac007523687571ee0cc1ec54c511a893f74f1d`), `proj.db` 10,280,960 바이트 (sha256 `37165492257d87ad504c0f7097b96f3bd504d1238bed292ecb73273ab5ae4ebf`) |
| PROJ (`proj-sys` `0.27.0` bundled 소스 빌드, 내장 `proj.db` 포함) | 9.6.2 (내장 EPSG v12.013, 2025-05-26) | **MIT** · 내장 `proj.db` 는 EPSG 이용 약관(무료 사용·재배포, 출처 「EPSG Geodetic Parameter Dataset, IOGP」 표기, 자료를 고쳐 EPSG 이름으로 내지 않음) | 정적 | 앱 동봉 (`ka-hgis.exe` 안에 포함) | https://proj.org/en/stable/about.html · https://epsg.org/terms-of-use.html |
| SQLite (`libsqlite3-sys` `0.30.1` bundled — `rusqlite`, PROJ, `gdal` 기능의 GDAL GPKG/SQLite 드라이버 공유) | 3.46.0 | **Public domain** | 정적 | 앱 동봉 (`ka-hgis.exe` 안에 포함; 빌드용 명령줄 도구 `sqlite3.exe` 3.46.0 은 CI·빌드 전용) | https://www.sqlite.org/copyright.html |
| GEOS (`geos-src` `0.2.5` 소스 빌드) | 3.15.1 | **LGPL-2.1** (알려진 항목 `LC2`, 지시 R2-3a 에서 변경 없음. 현재 앱 자체는 GPL-2.0-or-later 라 정적 링크 가능하며 받은 사람은 앱 소스와 GEOS 소스를 받을 수 있다; 카피레프트 제거 전 `LC2` 에서 전환 예정) | 정적 | 앱 동봉 (`ka-hgis.exe` 안에 포함) | https://libgeos.org/project/license/ |

Rust 래퍼·빌드 크레이트(`crates/strata-engine/Cargo.toml`):

| 크레이트 | 판 | 라이선스 | 공식 근거 |
| --- | --- | --- | --- |
| `proj` · `proj-sys` | `=0.31.0` · 0.27.0 (`gdal-src` 0.3.0+3.12.1 이 `proj-sys ^0.27.0` (`links = "proj"`) 을 고정하므로 `proj` 0.32.0/`proj-sys` 0.28.0 으로 올리지 않음, U4-2) | MIT 또는 Apache-2.0 | https://github.com/georust/proj |
| `geos` · `geos-sys` · `geos-src` | 11.3.1 · 2.0.10 · 0.2.5 | 크레이트 MIT (컴파일되는 GEOS C++ 소스는 위 표의 LGPL-2.1) | https://github.com/georust/geos |
| `libsqlite3-sys` | `=0.30.1` (`gdal-src` 0.3.0+3.12.1 · `proj-sys` 0.27.0 이 `<0.36` 만 허용; `RUSTSEC-2026-0459` 해소는 `gdal-src`/`proj-sys` 가 `>=0.39` 지원 후 전환 예정, U4-2) | 크레이트 MIT (컴파일되는 SQLite C 소스는 Public domain) | https://github.com/rusqlite/rusqlite |
| `link-cplusplus` | 1.0.12 | MIT 또는 Apache-2.0 | https://github.com/dtolnay/link-cplusplus |
| `gdal` · `gdal-sys` (기능 `gdal`) | 0.19.0 · 0.12.0 | MIT | https://github.com/georust/gdal |
| `gdal-src` (기능 `gdal`) | 0.3.0+3.12.1 | 빌드 스크립트 MIT, 동봉 GDAL 3.12.1 소스는 `source/LICENSE.TXT` (위 GDAL/OGR 행 참조) | https://github.com/georust/gdal |

C++ 앱(OSGeo4W)은 PROJ 9.8.1(EPSG v12.029)·GEOS 3.15.0 이다. 한반도 기준점 변환은 1 mm 안, makeValid 결과는 정규화 비교로 같다(`crates/strata-engine/src/*_tests.rs`).

Rust 앱 효과음 출력 크레이트(`crates/strata-app/Cargo.toml`, 지시 SND1 — 오디오 파일 디코더 기능은 모두 끄고 `playback` 만 사용하며, 효과음 파형은 제3자 음원 없이 앱 코드 `crates/strata-app/src/sound_synth.rs` 에서 직접 합성):

| 크레이트 | 판 | 라이선스 | 공식 근거 |
| --- | --- | --- | --- |
| `rodio` (`default-features = false`, `features = ["playback"]`) | 0.23.0 | MIT 또는 Apache-2.0 | https://github.com/RustAudio/rodio |
| `cpal` | 0.18.2 | Apache-2.0 (Windows 에서는 OS 기본 WASAPI 시스템 DLL 만 호출하며 동봉 네이티브 C/C++ 코드 없음) | https://github.com/RustAudio/cpal |
| `dasp_sample` | 0.11.0 | MIT 또는 Apache-2.0 | https://github.com/RustAudio/sample |
| `num-rational` · `num-bigint` · `num-integer` | 0.4.2 · 0.4.8 · 0.1.47 | MIT 또는 Apache-2.0 | https://github.com/rust-num/num-rational |
| `windows` · `windows-core` 및 하위 `windows-*` (`windows-collections` 0.3.2, `windows-future` 0.3.2, `windows-implement` 0.60.2, `windows-interface` 0.59.3, `windows-numerics` 0.3.1, `windows-result` 0.4.1, `windows-strings` 0.5.1, `windows-threading` 0.2.1) | 0.62.2 등 | MIT 또는 Apache-2.0 | https://github.com/microsoft/windows-rs |
| 비-Windows 대상 전용 잠금 항목(`Cargo.lock` 에만 기록, Windows 실행 파일에는 컴파일·링크되지 않음): `alsa` 0.11.0 (`Apache-2.0 OR MIT`)·`alsa-sys` 0.4.0 (`MIT`, Linux 에서만 시스템 공유 DLL `libasound.so.2` 동적 링크), `coreaudio-rs` 0.14.2 (`MIT OR Apache-2.0`), `mach2` 0.6.0 (`BSD-2-Clause OR MIT OR Apache-2.0`), `objc2-audio-toolbox`·`objc2-avf-audio`·`objc2-core-audio`·`objc2-core-audio-types` 0.3.2 (`Zlib OR Apache-2.0 OR MIT`), `num-derive` 0.4.2 (`MIT OR Apache-2.0`) | 각 판 | 허용 라이선스 (Windows 동봉물에 GPL·LGPL·MPL 구성 요소 없음) | 각 크레이트 저장소 (`Cargo.lock`) |

## 함께 두는 별도 프로그램

| 구성 | 라이선스 | 받은 파일·소스 주소·sha256 |
| --- | --- | --- |
| LibreDWG 0.14 (`tools/libredwg/dwg2dxf.exe`) | GPLv3 이상, 별도 프로세스(링크하지 않는다). 전문은 `tools/libredwg/COPYING` | https://github.com/LibreDWG/libredwg/releases/download/0.14/libredwg-0.14.tar.xz · sha256 `62ebb73b984f865960f20ed26619ea5f8789d5e3fd088fa40a2598384da81275`. 앱에 넣은 Windows 판: https://github.com/LibreDWG/libredwg/releases/download/0.14/libredwg-0.14-win64.zip · sha256 `1ad7e15344d20b3426c3435b078d82fb84b35062815946b2cca9c5fc9810fea8`. 자세한 내용은 `tools/libredwg/SOURCE.txt` |

## 글꼴

맑은 고딕(Malgun Gothic)은 **Windows에 설치된 글꼴을 이름만 지정**한다. 기본 화면 글꼴이다(아래 IBM Plex 는 선택 사항). 재배포 조건은 Microsoft 글꼴 라이선스를 따른다.

`data/fonts/` 에 동봉하는 글꼴 (2026-09-29, 사용자 승인으로 추가; 기본은 꺼져 있고 `KA_HGIS_BUNDLED_FONTS=1` 로 켠다):

| 글꼴 | 버전 | 출처 | 라이선스 |
|---|---|---|---|
| IBM Plex Sans KR (Regular·Medium·SemiBold·Bold, hinted TTF) | 1.1.0 | github.com/IBM/plex 릴리스 `@ibm/plex-sans-kr@1.1.0` | SIL Open Font License 1.1 — `data/fonts/LICENSE-IBM-Plex-Sans-KR.txt` |
| IBM Plex Mono (Regular·Medium·Bold, TTF) | 2.5.0 | github.com/IBM/plex 릴리스 `@ibm/plex-mono@2.5.0` | SIL Open Font License 1.1 — `data/fonts/LICENSE-IBM-Plex-Mono.txt` |

OFL 1.1 은 글꼴 파일을 소프트웨어와 함께 재배포하는 것을 허용한다(글꼴 자체를 단독 판매하지 않고, 이름을 바꾸어 개작하지 않는 한). 출처 URL 과 sha256 은 `data/fonts/README.md` 에 있다.

## 지도·자료 (런타임 다운로드)

VWorld, 국토정보플랫폼, 국가유산 공간정보, 흙토람, KIGAM 등은 **제공처 이용조건**이 별도이다. API 키는 앱에 넣지 않는다.

## 포터블 폴더에서 위치

- 이 파일: `THIRD_PARTY_NOTICES.md` (폴더 루트)
- 앱 GPL: `LICENSE`(고지), `COPYING`(GNU GPL v2 전문)
- QGIS 원본 고지: `licenses/QGIS-LICENSE`, `QGIS-AUTHORS`, `QGIS-CONTRIBUTORS` (`scripts/make-portable.ps1`이 복사)
- **번들 DLL 목록:** `licenses/BUNDLED-COMPONENTS.txt`. 폴더에 넣은 DLL 마다 어느 OSGeo4W 패키지(이름-판)에서 왔는지 적는다(OSGeo4W `etc/setup` 의 설치 목록으로 만든다). 목록에 없는 VC++ 런타임은 Windows System32 의 재배포 파일이다.
- **대응 소스:** `source/ka-hgis-source.zip` 에 그 EXE 를 만든 ka-hgis 소스(src·tests·data·cmake·scripts·CMake 파일·라이선스)를 함께 넣는다. 저장소 공개 여부와 상관없이 받은 사람이 소스를 갖는다. 판 식별은 `PORTABLE-MANIFEST.json` 의 `gitDescribe`·`executableSha256`.
- QGIS·Qt·GDAL 등 번들 라이브러리의 소스: `BUNDLED-COMPONENTS.txt` 의 패키지 이름-판으로 OSGeo4W 배포처(https://download.osgeo.org/osgeo4w/v2/)의 소스 묶음(`-src`)을 찾거나 각 프로젝트 공식 저장소의 같은 판을 받는다.

## Rust 앱(hgis-rust) 참조 벡터 레이어 그리기 — `crates/strata-app`

받은 참조 자료(수치지형도 선, 지질도·토양도 면, 지적 필지)는 화면 밖 스레드에서 그림 한 장으로 그려 지도에 올린다. 자료 파일(GeoPackage)과 받은 도엽(DXF)은 위 표의 GDAL 로 읽고 쓴다(앱이 `strata-engine` 의 기능 `gdal` 을 켠다).

| 구성 | 판 | 라이선스 | 공식 근거 |
| --- | --- | --- | --- |
| Rust 크레이트 `tiny-skia` (`default-features = false`, `features = ["std", "simd"]`) · `tiny-skia-path` | `=0.11.4` (2024-02-04) | BSD-3-Clause (Skia 에서 옮긴 코드 포함: Google Inc. BSD-3-Clause) | https://github.com/linebender/tiny-skia |
| 그 하위 `arrayref` 0.3.x · `arrayvec` 0.7.x · `bytemuck` 1.x · `cfg-if` 1.x · `log` 0.4.x · `strict-num` 0.1.x | Cargo.lock 기록 판 | BSD-2-Clause · MIT 또는 Apache-2.0 · Zlib 또는 Apache-2.0 또는 MIT · MIT 또는 Apache-2.0 · MIT 또는 Apache-2.0 · MIT | 각 크레이트의 crates.io 페이지 |

## Rust 앱(hgis-rust) 지도 엔진 연결 — `crates/strata-mapengine`

받은 참조 지도(지질도 등)의 글자를 겹치지 않게 놓는 일을 RustGIS 엔진에 맡긴다(사용자 지시 2026-11-13 「rustgis 필요한 기능 다 사용해서 진행」, 2026-11-15 「깃허브 rust gis가있다」). C++ 앱에서 QGIS 가 하던 자리다. 이 크레이트만 RustGIS 를 부른다.

| 구성 | 판 | 라이선스 | 공식 근거 |
| --- | --- | --- | --- |
| RustGIS 크레이트 `rustgis-data` · `rustgis-geom` · `rustgis-map` · `rustgis-render` (그 안에서 `rustgis-tiles`) — crates.io 에 없어 git 커밋으로 고정 | v0.6.0 (`6db08fe7203a54d568deeefcc21f6a7dcc38f26a`, 2026-11-09) | **Apache-2.0** | https://github.com/opengeos/RustGIS · https://rustgis.app · 저장소의 `LICENSE` · `ATTRIBUTION.md` · `THIRD-PARTY-LICENSES.txt` |
| `rusqlite` `=0.41.1` 의 **고친 사본** (`third-party/rusqlite-0.41.1`, 네 군데, `STRATA-CHANGES.md`) — U4-2 에서 워크스페이스 전체(`strata-storage`·`strata-paleo`·`strata-app`·`strata-check-export`·`rustgis-data`)를 `0.32`/`0.41` 이중 링크 없이 단일 `=0.41.1` (`default-features = false`, `bundled`·`functions`) 로 통합하고 GDAL·PROJ 가 받는 `libsqlite3-sys` `=0.30.1` 에 맞춤 | `=0.41.1` (2026-10-28) | MIT (사본 폴더의 `LICENSE`) | https://github.com/rusqlite/rusqlite |
| Natural Earth 1:110m 자료 5개 (`third-party/rustgis-data`, RustGIS 그리기 크레이트가 빌드할 때 넣는 견본; Strata 화면에는 쓰지 않음) | RustGIS v0.6.0 배포본 | Public domain | https://www.naturalearthdata.com/about/terms-of-use/ |
| `geo` (0.29 → 0.33, RustGIS 와 같은 판) 과 그 하위 `i_overlay` · `i_float` · `i_shape` 등 | Cargo.lock 기록 판 | MIT 또는 Apache-2.0 · MIT | https://github.com/georust/geo |
| RustGIS 가 끌어오는 그 밖의 크레이트 181개 (2026-11-15 `cargo metadata` 로 확인: `parquet` · `arrow-*` · `lyon` · `ab_glyph` · `proj4rs` · `flatgeobuf` · `calamine` · `rustls` · `aws-lc-rs` 등) | Cargo.lock 기록 판 | MIT · Apache-2.0 · BSD-2-Clause · BSD-3-Clause · ISC · Zlib · CC0-1.0 · Unlicense · Unicode-3.0 · CDLA-Permissive-2.0(인증서 목록) · `epaint_default_fonts` 0.37 의 글꼴(OFL-1.1, Ubuntu Font Licence 1.0). **GPL · AGPL · LGPL · MPL 없음** | 각 크레이트의 crates.io 기록 |

RustGIS 의 자료 크레이트에는 웹 주소에서 읽는 기능이 들어 있지만, Strata 는 조사 폴더의 파일을 읽는 함수와 그리는 함수만 부른다(외부 접속 없음). 컴파일러는 1.91.1 → 1.99.1 → 1.100.1(Edition 2024, U4-1)로 올렸으며, Windows 파일 대화상자 크레이트 `rfd` 는 `=0.18.0` (`default-features = false`, **MIT**, 2026-11-07 배포, https://github.com/PolyMeilex/rfd, Windows 하위 의존 `windows-sys` 0.61 `MIT OR Apache-2.0`)으로 올리고 미사용 `wgpu` 24.0.5 선언을 제거했다.

## Rust 앱(hgis-rust) 숨은 웹 엔진 — `crates/strata-webview`

로그인 세션이 필요한 자료 제공 사이트(국토지리정보원 등)와 통신하려고 Windows 구성 요소인 Microsoft Edge WebView2 런타임을 화면에 보이지 않는 자식 창으로 부른다(런타임 판 측정 2026-11-14, 크레이트 판은 2026-11-15 에 `Cargo.lock` 과 다시 대조, 지시 F4-a). `[target.'cfg(windows)'.dependencies]` 로 Windows 에서만 연결되고 다른 운영체제에서는 빈 크레이트로 컴파일된다. 아직 `strata-app` 에는 연결하지 않았다(F4-e 에서 연결). `webview2-com` 과 `windows-core` 는 `wry` 가 끌어오는 전이 의존이다.

| 구성 | 판 | 라이선스 | 공식 근거 |
| --- | --- | --- | --- |
| Microsoft Edge WebView2 Runtime (`msedgewebview2.exe`, `EmbeddedBrowserWebView.dll`) | Windows 구성 요소 (`157.0.4341.60` 측정, 런타임 동적 호출, 우리가 배포하지 않음) | Microsoft Edge WebView2 런타임 약관 (OS 내장 구성 요소) | https://developer.microsoft.com/en-us/microsoft-edge/webview2/ |
| Microsoft Edge WebView2 SDK 정적 로더 (`WebView2LoaderStatic.lib`, `webview2-com-sys` 가 MSVC 타깃에서 정적 링크) | `webview2-com-sys` 0.39.1 내장 | BSD-3-Clause (Microsoft Corporation, WebView2 SDK 재배포 로더) | https://www.nuget.org/packages/Microsoft.Web.WebView2 · https://github.com/tauri-apps/webview2-rs |
| Rust 크레이트 `wry` (`default-features = false`) 의 **고친 사본** (`third-party/wry-0.57.1`, 한 군데, `STRATA-CHANGES.md`) — 팝업 다운로드 진행 중 `WindowCloseRequested` 로 컨테이너 HWND 가 즉시 파괴되어 `DownloadOperation::StateChanged` 완료 신호가 유실되는 문제를 방지 | `=0.57.1` (2026-10-23) | Apache-2.0 또는 MIT | https://github.com/tauri-apps/wry |
| Rust 크레이트 `webview2-com` 0.39.1 · `webview2-com-sys` 0.39.1 · `webview2-com-macros` 0.8.1 | 0.39.1 / 0.8.1 | MIT | https://github.com/tauri-apps/webview2-rs |
| Rust 크레이트 `windows` 0.62.2 · `windows-core` 0.62.2 · `windows-implement` 0.60.2 · `windows-interface` 0.59.3 · `windows-result` 0.4.1 · `windows-strings` 0.5.1 · `windows-numerics` 0.3.1 · `windows-collections` 0.3.2 · `windows-future` 0.3.2 · `windows-threading` 0.2.1 · `windows-version` 0.1.7 · `windows-sys` 0.45.0 · `windows-targets` 0.42.2 · `windows_*` 0.42.2 | — | MIT 또는 Apache-2.0 | https://github.com/microsoft/windows-rs |
| Rust 크레이트 `http` 1.5.0 · `cookie` 0.18.2 · `time` 0.3.55(`time-core` 0.1.9 · `time-macros` 0.2.32 · `deranged` 0.5.9 · `num-conv` 0.2.2 · `powerfmt` 0.2.1) · `base64` 0.23.1 · `crossbeam-channel` 0.5.17 · `dirs` 7.0.0 · `dtoa` 1.0.11 · `siphasher` 1.0.4 · `tao-macros` 0.1.4 | — | MIT 또는 Apache-2.0 | https://crates.io/crates/wry |
| Rust 크레이트 `dunce` 1.0.5 | 1.0.5 | CC0-1.0 또는 MIT-0 또는 Apache-2.0 | https://gitlab.com/kornelski/dunce |
| 비 Windows 타깃 전용 전이 의존(`Cargo.lock` 기록용, Windows 빌드에서는 컴파일하지 않음): `dom_query` 0.28.0 · `derive_more` 2.1.1 · `derive_more-impl` 2.1.1 · `phf` / `phf_*` 0.13.1 · `new_debug_unreachable` 1.0.6 · `precomputed-hash` 0.1.1 (`MIT`), `html5ever` 0.39.0 · `markup5ever` 0.39.0 · `servo_arc` 0.4.3 · `string_cache` 0.9.0 · `string_cache_codegen` 0.6.1 · `tendril` 0.5.1 · `web_atoms` 0.2.6 · `cesu8` 1.1.0 · `jni` 0.21.1 (`MIT 또는 Apache-2.0`), `objc2-exception-helper` 0.1.1 · `objc2-ui-kit` 0.3.2 · `objc2-web-kit` 0.3.2 (`Zlib 또는 Apache-2.0 또는 MIT`), `cssparser` 0.37.0 · `cssparser-macros` 0.7.1 · `dtoa-short` 0.3.5 · `selectors` 0.38.0 (`MPL-2.0`, 무수정) | — | 위 표기 참조 (GPL/AGPL/LGPL 없음) | https://crates.io/crates/wry |

The Windows-only `strata-heritage-run` fixture example directly uses the already locked
`winit =0.30.13` with default features disabled and `rwh_06` enabled to create an initially invisible test parent.
Winit is Apache-2.0 (the winit contributors; https://github.com/rust-windowing/winit,
package `LICENSE`). This adds a test dependency edge, not a new package or native loader.
Its existing Windows dependencies include `windows-sys`/`windows-targets` (MIT or Apache-2.0),
`unicode-segmentation` (MIT or Apache-2.0), and common Rust support crates recorded in Cargo.lock;
`build.rs` only declares platform aliases through `cfg_aliases` (MIT).
The product keeps using its existing main application window as the hidden browser parent.

## Rust 앱(hgis-rust) 도면 PDF 글꼴 — `crates/strata-layout`

조판 PDF는 그 페이지가 쓰는 글자만 추린 TrueType 부분집합을 `FontFile2`로 넣는다
(`LayoutService.cpp:394`의 맑은 고딕). 글꼴 파일을 새로 배포하지 않는다. 기계에
`C:\Windows\Fonts\malgun.ttf`가 있으면 그것을 읽고, 없으면 저장소에 이미 있는
OFL 글꼴(있으면 Noto Sans KR, 아니면 `data/fonts/IBMPlexSansKR-Regular.ttf`)을 쓴다.

| 크레이트 | 판 | 라이선스 | 하는 일 |
| --- | --- | --- | --- |
| `ttf-parser` | `=0.25.1` (2025-01-10) | MIT 또는 Apache-2.0 | TrueType 표(cmap, glyf, loca, hmtx)를 읽어 부분집합을 만든다. 네이티브 코드 없음 | https://github.com/harfbuzz/ttf-parser |

## Rust 앱(hgis-rust) 화면 UI·글자 렌더러 — `crates/strata-app` (U4-3)

`eframe`·`egui`·`epaint` 를 `0.31.1` → `=0.37.0` (2026-10-15 배포, `default-features = false` 로 `wgpu`·`system_fonts` 제외, `glow`·`accesskit`·`clipboard`·`default_fonts`·`links` 만 사용)으로 올려 RustGIS 와 `epaint_default_fonts 0.37.0` 을 공유한다.

| 구성 | 판 | 라이선스 | 공식 근거 |
| --- | --- | --- | --- |
| `eframe` · `egui` · `epaint` · `emath` · `ecolor` · `egui-winit` · `egui_glow` | `=0.37.0` (2026-10-15) | MIT 또는 Apache-2.0 | https://github.com/emilk/egui |
| `epaint_default_fonts` (RustGIS 와 단일 판 공유) | 0.37.0 (2026-10-15) | `(MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0` | https://github.com/emilk/egui |
| `glow` | 0.17.0 (2026-03-07) | MIT 또는 Apache-2.0 또는 Zlib | https://github.com/grovesNL/glow |
| `skrifa` 0.44.0 · `read-fonts` 0.41.0 · `font-types` 0.12.7 · `harfrust` 0.12.0 (`MIT`) · `vello_cpu` 0.2.0 · `vello_common` 0.2.0 · `glifo` 0.3.0 · `guillotiere` 0.7.0 · `kurbo` 0.13.1 · `peniko` 0.6.1 · `color` 0.3.3 · `fearless_simd` 0.4.1 · `linebender_resource_handle` 0.1.1 · `polycool` 0.4.0 · `unicode-general-category` 1.1.0 (`Apache-2.0`) · `itertools` 0.15.0 · `send_wrapper` 0.6.0 · `arrayvec` 0.7.9 | Cargo.lock 기록 판 (모두 2026-12-06 이전 배포) | MIT 또는 Apache-2.0 (단독 표기 별도 기재) | https://github.com/linebender/vello · https://github.com/googlefonts/fontations |
| `self_cell` | 1.3.0 (2026-07-16) | **Apache-2.0** (`Apache-2.0 OR GPL-2.0-only` 이중 라이선스 중 Apache-2.0 선택) | https://github.com/Voultapher/self_cell |
| `accesskit` 0.25.2 · `accesskit_consumer` 0.39.3 · `accesskit_windows` 0.35.3 · `accesskit_winit` 0.34.3 (`Apache-2.0`) | Cargo.lock 기록 판 (2026-12-06 이전 배포) | MIT 또는 Apache-2.0 / Apache-2.0 | https://github.com/AccessKit/accesskit |
| 비 Windows 타깃 전용 전이 의존(`Cargo.lock` 기록용, Windows 빌드 미포함): `accesskit_atspi_common` 0.21.2 · `accesskit_ios` 0.3.0 · `accesskit_macos` 0.27.3 · `accesskit_unix` 0.24.2 · `atspi` 0.29.0 · `atspi-common` 0.13.0 · `atspi-proxies` 0.13.0 · `phf` / `phf_*` 0.14.0 · `zbus` / `zbus_*` 5.19.0 / 4.3.5 / 5.2.1 · `zbus-lockstep*` 0.5.2 · `zcheapstr` 1.4.0 · `zvariant*` 5.15.1 / 4.2.0 | Cargo.lock 기록 판 (모두 2026-12-06 이전 배포) | MIT 또는 Apache-2.0 (GPL·AGPL·LGPL·MPL 없음) | 각 크레이트 crates.io 기록 |

## 내장 대한민국 행정경계 자료 (`data/korea_admin_boundaries.json`)

지역 · 지번 검색 팝업이 오프라인이거나 VWorld 응답 전에도 즉시 실제 한반도 행정경계를 그리도록 시·도 17개와 시·군·구 250개 경계를 단순화·정수 양자화(`0..1023`)해 저장소에 동봉한다.

| 자료 | 출처 | 라이선스 | 가공 내용 |
| --- | --- | --- | --- |
| `data/korea_admin_boundaries.json` (45,591 바이트) | 통계청 통계지리정보서비스(SGIS) 2018년 센서스용 행정구역 경계 (`southkorea/southkorea-maps`: `kostat/2018/json/skorea-provinces-2018-topo-simple.json`, `skorea-municipalities-2018-topo-simple.json`) | **공공누리 제1유형 (KOGL Type 1 — 출처표시)** · https://www.kogl.or.kr/info/license.do (상업적 이용·변형 허용, 카피레프트 없음) | 공유 아크 Douglas-Peucker 단순화, 극소 무인도 정리, `0..1023` 정수 델타 양자화, `강원특별자치도`·`전북특별자치도` 명칭 갱신, `군위군`(37310) → `대구광역시` 편입 반영 |
