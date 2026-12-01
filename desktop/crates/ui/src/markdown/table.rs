use gpui::Div;

use super::*;
use crate::type_scale::TypeScaled;

const SQUEEZED_COLUMN: f32 = 48.;
const ROUNDING_SLACK: f32 = 1.;
const FITS_KEPT: usize = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct ColumnFit {
    narrowest: f32,
    natural: f32,
}

impl ColumnFit {
    fn widen(self, other: ColumnFit) -> ColumnFit {
        ColumnFit {
            narrowest: self.narrowest.max(other.narrowest),
            natural: self.natural.max(other.natural),
        }
    }

    fn padded(self, padding: f32) -> ColumnFit {
        ColumnFit {
            narrowest: (self.narrowest + padding).ceil() + ROUNDING_SLACK,
            natural: (self.natural + padding).ceil() + ROUNDING_SLACK,
        }
    }

    fn wrappable(self) -> f32 {
        (self.natural - self.narrowest).max(0.)
    }
}

fn fitted_column(cell: Div, fit: ColumnFit, last: bool) -> Div {
    cell.flex_basis(px(fit.narrowest))
        .flex_grow(if last {
            fit.wrappable().max(1.)
        } else {
            fit.wrappable()
        })
        .min_w(px(fit.narrowest.min(SQUEEZED_COLUMN)))
        .when(!last, |cell| cell.max_w(px(fit.natural)))
}

struct KeptFits {
    table: Arc<Block>,
    key: FitKey,
    fits: Rc<Vec<ColumnFit>>,
}

#[derive(Clone, PartialEq)]
struct FitKey {
    family: SharedString,
    mono: SharedString,
    text: Pixels,
    header: Pixels,
}

thread_local! {
    static KEPT: RefCell<Vec<KeptFits>> = const { RefCell::new(Vec::new()) };
}

impl Context<'_> {
    pub(super) fn table(
        &self,
        id: ElementId,
        header: &[Vec<Inline>],
        rows: &[Vec<Vec<Inline>>],
        piece: Option<&pieces::Piece>,
    ) -> AnyElement {
        let look = &self.look.table;
        let offset = piece.map_or(0, |piece| piece.offset);
        let fits = match piece.and_then(|piece| piece.whole_table.clone()) {
            Some(whole) => self.kept_fits(whole),
            None => Rc::new(self.column_fits(header, rows)),
        };
        let columns = fits.len();
        let cell = |row: usize, column: usize, inlines: &[Inline], head: bool| {
            let cell_id =
                ElementId::NamedChild(Arc::new(id.clone()), format!("{row}:{column}").into());
            let selector = format!("table-cell-{row}:{column}");
            fitted_column(div(), fits[column], column + 1 == columns)
                .debug_selector(move || selector.clone())
                .px(look.cell_padding_x)
                .py(look.cell_padding_y)
                .when(column > 0, |cell| cell.border_l_1().border_color(look.rule))
                .when(head, |cell| {
                    cell.text_step(look.header_size)
                        .when_some(look.header_fill, |cell, fill| cell.bg(fill))
                })
                .child(self.text(
                    cell_id,
                    inlines,
                    if head {
                        look.header_size.px()
                    } else {
                        look.text_size.px()
                    },
                    if head { look.header_ink } else { self.look.ink },
                    head.then_some(look.header_weight),
                    head,
                ))
        };
        let row = |index: usize, cells: &[Vec<Inline>], head: bool| {
            div()
                .flex()
                .when(index > 0, |row| row.border_t_1().border_color(look.rule))
                .children((0..columns).map(|column| {
                    cell(
                        index,
                        column,
                        cells.get(column).map_or(&[][..], Vec::as_slice),
                        head,
                    )
                }))
        };
        div()
            .rounded(look.radius)
            .border_1()
            .border_color(look.ring)
            .overflow_hidden()
            .when_some(look.fill, |table, fill| table.bg(fill))
            .when_some(piece, |table, piece| piece.frame(table))
            .text_step(look.text_size)
            .line_height(look.line_height)
            .when(pieces::opens(piece), |table| {
                table.child(row(0, header, true))
            })
            .children(
                rows.iter()
                    .enumerate()
                    .map(|(index, cells)| row(offset + index + 1, cells, false)),
            )
            .into_any_element()
    }

    fn kept_fits(&self, whole: Arc<Block>) -> Rc<Vec<ColumnFit>> {
        let key = self.fit_key();
        let kept = KEPT.with_borrow(|kept| {
            kept.iter()
                .find(|kept| Arc::ptr_eq(&kept.table, &whole) && kept.key == key)
                .map(|kept| kept.fits.clone())
        });
        if let Some(fits) = kept {
            return fits;
        }
        let fits = Rc::new(match &*whole {
            Block::Table { header, rows, .. } => self.column_fits(header, rows),
            _ => Vec::new(),
        });
        KEPT.with_borrow_mut(|kept| {
            if kept.len() >= FITS_KEPT {
                kept.remove(0);
            }
            kept.push(KeptFits {
                table: whole,
                key,
                fits: fits.clone(),
            });
        });
        fits
    }

    fn fit_key(&self) -> FitKey {
        FitKey {
            family: self.window.text_style().font().family,
            mono: self.look.mono_family.clone(),
            text: self.look.table.text_size.px(),
            header: self.look.table.header_size.px(),
        }
    }

    fn column_fits(&self, header: &[Vec<Inline>], rows: &[Vec<Vec<Inline>>]) -> Vec<ColumnFit> {
        let look = &self.look.table;
        let columns = header
            .len()
            .max(rows.iter().map(Vec::len).max().unwrap_or(0));
        (0..columns)
            .map(|column| {
                let header_fit = header.get(column).map_or_else(ColumnFit::default, |cell| {
                    self.cell_fit(cell, look.header_size.px(), Some(look.header_weight))
                });
                let fit = rows
                    .iter()
                    .filter_map(|row| row.get(column))
                    .map(|cell| self.cell_fit(cell, look.text_size.px(), None))
                    .fold(header_fit, ColumnFit::widen);
                let border = if column > 0 { 1. } else { 0. };
                fit.padded(2. * look.cell_padding_x.as_f32() + border)
            })
            .collect()
    }

    fn cell_fit(&self, inlines: &[Inline], size: Pixels, weight: Option<FontWeight>) -> ColumnFit {
        let look = self.look;
        let chip = look.inline_code;
        let chip_pads = 2. * chip.pad_x.as_f32();
        let reference = link_status::REFERENCE_ICON + link_status::REFERENCE_GAP;
        let base = self.window.text_style().font();
        let system = self.window.text_system();
        let measure = |text: &str, font: &Font, size: Pixels| {
            if text.is_empty() {
                return 0.;
            }
            let text = text.replace('\n', " ");
            let run = TextRun {
                len: text.len(),
                font: font.clone(),
                color: Hsla::default(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            system
                .shape_line(SharedString::from(text), size, &[run], None)
                .width
                .as_f32()
        };
        let mut fit = ColumnFit::default();
        let mut code_before = false;
        let mut link_before: Option<&str> = None;
        for inline in inlines {
            let code = inline.style.code && !inline.text.is_empty();
            let mut font = base.clone();
            if let Some(weight) = weight {
                font.weight = weight;
            }
            if inline.style.bold {
                font.weight = look.strong_weight;
            }
            if inline.style.italic {
                font.style = FontStyle::Italic;
            }
            if inline.style.code || inline.style.math {
                font.family = look.mono_family.clone();
            }
            let inline_size = if code { size * chip.em } else { size };
            fit.natural += measure(&inline.text, &font, inline_size);
            if code && !code_before {
                fit.natural += chip_pads;
            }
            let link = inline.link.as_deref();
            if self.handlers.references.is_some() && link.is_some() && link != link_before {
                fit.natural += reference;
            }
            let unit = if code && chip.atomic {
                measure(&inline.text, &font, inline_size) + chip_pads
            } else {
                let word = inline
                    .text
                    .split_whitespace()
                    .max_by_key(|word| word.chars().count())
                    .unwrap_or_default();
                measure(word, &font, inline_size) + if code { chip_pads } else { 0. }
            };
            fit.narrowest = fit.narrowest.max(unit);
            code_before = code;
            link_before = link;
        }
        fit.narrowest = fit.narrowest.min(fit.natural);
        fit
    }
}
