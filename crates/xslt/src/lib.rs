//! XSL style sheets for Import Records › XML (IO-03), through xrust. In a crate
//! of its own: xrust's generic code takes minutes to compile, and every crate
//! that names it compiles it again.

/// XSL style sheets are not applied in the web build.
#[cfg(target_arch = "wasm32")]
pub fn xslt(_xml: &str, _xsl: &str) -> Result<String, String> {
    Err("XSL style sheets are not available in the browser".into())
}

/// Applies an XSL style sheet to an XML document (Import Records › XML
/// Data Source, "Specify XSL style sheet"); the result must be
/// FMPXMLRESULT to be imported. `xsl:include` and `xsl:import` are not
/// resolved.
#[cfg(not(target_arch = "wasm32"))]
pub fn xslt(xml: &str, xsl: &str) -> Result<String, String> {
    use xrust::item::{Item, Node, SequenceTrait};
    use xrust::parser::ParseError;
    use xrust::transform::context::StaticContextBuilder;
    use xrust::trees::smite::RNode;
    use xrust::xdmerror::{Error, ErrorKind};
    fn doc(s: &str) -> Result<RNode, Error> {
        let d = RNode::new_document();
        // Only the document's own namespace declarations.
        let undeclared = |_: &_| {
            Err(ParseError::MissingNameSpace {
                prefix: None,
                nsuri: None,
                message: None,
            })
        };
        xrust::parser::xml::parse(d.clone(), s, Some(undeclared))?;
        Ok(d)
    }
    let e = |e: Error| e.to_string();
    let src = doc(xml).map_err(e)?;
    let mut ctx = xrust::xslt::from_document(doc(xsl).map_err(e)?, None, doc, |_| {
        Err(Error::new(ErrorKind::NotImplemented, "not supported"))
    })
    .map_err(e)?;
    ctx.context(vec![Item::Node(src)], 0);
    ctx.result_document(RNode::new_document());
    let mut sc = StaticContextBuilder::new()
        .message(|_| Ok(()))
        .external(|_| Err(Error::new(ErrorKind::NotImplemented, "not supported")))
        .parser(|_| Err(Error::new(ErrorKind::NotImplemented, "not supported")))
        .build();
    Ok(ctx.evaluate(&mut sc).map_err(e)?.to_xml())
}
