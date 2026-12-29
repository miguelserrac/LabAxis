# Tablas NBS digitalizadas

`NBS_Tables_with_ErratumValues.csv` procede de NIST, «NBS Tables of Chemical
Thermodynamic Properties», conjunto de datos mds2-2124,
<https://doi.org/10.18434/M32124>. Se distribuye sin modificar. SHA-256:
`cb8a8b8b94a287e6e8c82eed8bad2cf9b611d574d1cfd95c8528d318dfef4b44`.

LabAxis usa una versión derivada, `crates/labaxis-data/compiled/nbs.tsv`. Autor
de los cambios: Miguel Serra Cortés. Fecha: diciembre de 2026. Cambios: se
conservan solo las sustancias en estado estándar con algún valor a 298,15 K y
1 bar; se omiten las disoluciones de concentración finita; la entropía cero de un
sólido, un líquido o un gas se trata como dato ausente; y se añade una columna
con la diferencia entre ΔfG° y ΔfH° − T·ΔfS°, que delata cifras mal
digitalizadas.

## Aviso de NIST

> This data/work was created by employees of the National Institute of Standards
> and Technology (NIST), an agency of the Federal Government. Pursuant to title
> 17 United States Code Section 105, works of NIST employees are not subject to
> copyright protection in the United States. This data/work may be subject to
> foreign copyright. The data/work is provided by NIST as a public service and is
> expressly provided “AS IS.” NIST MAKES NO WARRANTY OF ANY KIND, EXPRESS,
> IMPLIED OR STATUTORY, INCLUDING, WITHOUT LIMITATION, THE IMPLIED WARRANTY OF
> MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE, NON-INFRINGEMENT AND DATA
> ACCURACY. NIST does not warrant or make any representations regarding the use
> of the data or the results thereof, including but not limited to the
> correctness, accuracy, reliability or usefulness of the data. NIST SHALL NOT BE
> LIABLE AND YOU HEREBY RELEASE NIST FROM LIABILITY FOR ANY INDIRECT,
> CONSEQUENTIAL, SPECIAL, OR INCIDENTAL DAMAGES (INCLUDING DAMAGES FOR LOSS OF
> BUSINESS PROFITS, BUSINESS INTERRUPTION, LOSS OF BUSINESS INFORMATION, AND THE
> LIKE), WHETHER ARISING IN TORT, CONTRACT, OR OTHERWISE, ARISING FROM OR
> RELATING TO THE DATA (OR THE USE OF OR INABILITY TO USE THIS DATA), EVEN IF
> NIST HAS BEEN ADVISED OF THE POSSIBILITY OF SUCH DAMAGES. To the extent that
> NIST may hold copyright in countries other than the United States, you are
> hereby granted the non-exclusive irrevocable and unconditional right to print,
> publish, prepare derivative works and distribute the NIST data, in any medium,
> or authorize others to do so on your behalf, on a royalty-free basis throughout
> the world. You may improve, modify, and create derivative works of the data or
> any portion of the data, and you may copy and distribute such modifications or
> works. Modified works should carry a notice stating that you changed the data
> and should note the date and nature of any such change. Please explicitly
> acknowledge the National Institute of Standards and Technology as the source of
> the data. Permission to use this data is contingent upon your acceptance of the
> terms of this agreement and upon your providing appropriate acknowledgments of
> NIST’s creation of the data/work.
