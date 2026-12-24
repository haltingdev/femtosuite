//! ZUGFeRD (ADR 42): the Factur-X description in the PDF's XMP
//! metadata. Typst writes the PDF/A-3 file with the XML attached; the
//! standard also wants the XMP to name the attachment, its profile and
//! version, with the extension schema that PDF/A requires for any
//! property outside the standard ones.

use anyhow::{anyhow, Context};
use lopdf::{Document, Object};

/// ZUGFeRD 2.3, profile XRECHNUNG: the XML is an XRechnung (ADR 41).
pub const CONFORMANCE_LEVEL: &str = "XRECHNUNG";
const FX: &str = "urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#";

fn property(name: &str, description: &str) -> String {
    format!(
        "<rdf:li rdf:parseType=\"Resource\"><pdfaProperty:name>{name}</pdfaProperty:name>\
         <pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category>\
         <pdfaProperty:description>{description}</pdfaProperty:description></rdf:li>"
    )
}

/// The fx values themselves.
pub fn fx_description(file_name: &str) -> String {
    format!(
        "<rdf:Description rdf:about=\"\" xmlns:fx=\"{FX}\">\
         <fx:DocumentType>INVOICE</fx:DocumentType><fx:DocumentFileName>{file_name}</fx:DocumentFileName>\
         <fx:Version>1.0</fx:Version><fx:ConformanceLevel>{CONFORMANCE_LEVEL}</fx:ConformanceLevel></rdf:Description>"
    )
}

/// The fx extension schema, one entry of `pdfaExtension:schemas`.
pub fn fx_schema() -> String {
    format!(
        "<rdf:li rdf:parseType=\"Resource\">\
         <pdfaSchema:schema>Factur-X PDFA Extension Schema</pdfaSchema:schema>\
         <pdfaSchema:namespaceURI>{FX}</pdfaSchema:namespaceURI><pdfaSchema:prefix>fx</pdfaSchema:prefix>\
         <pdfaSchema:property><rdf:Seq>{}{}{}{}</rdf:Seq></pdfaSchema:property></rdf:li>",
        property("DocumentFileName", "The name of the embedded XML document"),
        property("DocumentType", "The type of the hybrid document in capital letters, e.g. INVOICE or ORDER"),
        property("Version", "The actual version of the standard applying to the embedded XML document"),
        property("ConformanceLevel", "The conformance level of the embedded XML document"),
    )
}

/// The XMP with Factur-X added: the fx schema joins the extension
/// schemas Typst already declares (one list, as PDF/A wants), or starts
/// that list when there is none.
pub fn with_factur_x(xmp: &str, file_name: &str) -> anyhow::Result<String> {
    const BAG: &str = "<pdfaExtension:schemas><rdf:Bag>";
    let xmp = match xmp.find(BAG) {
        Some(i) => format!("{}{}{}", &xmp[..i + BAG.len()], fx_schema(), &xmp[i + BAG.len()..]),
        None => {
            let end = xmp.rfind("</rdf:RDF>").ok_or_else(|| anyhow!("XMP without rdf:RDF"))?;
            let block = format!(
                "<rdf:Description rdf:about=\"\" xmlns:pdfaExtension=\"http://www.aiim.org/pdfa/ns/extension/\" \
                 xmlns:pdfaSchema=\"http://www.aiim.org/pdfa/ns/schema#\" xmlns:pdfaProperty=\"http://www.aiim.org/pdfa/ns/property#\">\
                 {BAG}{}</rdf:Bag></pdfaExtension:schemas></rdf:Description>",
                fx_schema()
            );
            format!("{}{block}{}", &xmp[..end], &xmp[end..])
        }
    };
    let end = xmp.rfind("</rdf:RDF>").ok_or_else(|| anyhow!("XMP without rdf:RDF"))?;
    Ok(format!("{}{}{}", &xmp[..end], fx_description(file_name), &xmp[end..]))
}

/// Add the Factur-X description to the XMP metadata of a PDF that
/// already has the XML attached.
pub fn add_factur_x_metadata(pdf: Vec<u8>) -> anyhow::Result<Vec<u8>> {
    let mut doc = Document::load_mem(&pdf).context("reading the generated PDF")?;
    let metadata_id = doc
        .catalog()
        .and_then(|c| c.get(b"Metadata"))
        .and_then(Object::as_reference)
        .map_err(|e| anyhow!("the PDF has no XMP metadata: {e}"))?;
    let stream = doc.get_object_mut(metadata_id).and_then(Object::as_stream_mut).map_err(|e| anyhow!("XMP stream: {e}"))?;
    let content = stream.decompressed_content().unwrap_or_else(|_| stream.content.clone());
    let xmp = String::from_utf8(content).context("XMP is not UTF-8")?;
    let xmp = with_factur_x(&xmp, crate::pdf::XML_NAME)?;
    // PDF/A: the metadata stream stays unfiltered.
    stream.dict.remove(b"Filter");
    stream.dict.remove(b"DecodeParms");
    stream.set_content(xmp.into_bytes());
    let mut out = Vec::with_capacity(pdf.len() + 4096);
    doc.save_to(&mut out).context("writing the PDF")?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_an_existing_schema_list_or_starts_one() {
        let typst = "<x:xmpmeta><rdf:RDF><rdf:Description><pdfaExtension:schemas><rdf:Bag><rdf:li>xmpMM</rdf:li></rdf:Bag></pdfaExtension:schemas></rdf:Description></rdf:RDF></x:xmpmeta>";
        let out = with_factur_x(typst, "xrechnung.xml").unwrap();
        assert_eq!(out.matches("<pdfaExtension:schemas>").count(), 1);
        assert!(out.contains("<rdf:Bag><rdf:li rdf:parseType=\"Resource\"><pdfaSchema:schema>Factur-X"));
        assert!(
            out.contains("<fx:DocumentFileName>xrechnung.xml</fx:DocumentFileName>")
                && out.ends_with("XRECHNUNG</fx:ConformanceLevel></rdf:Description></rdf:RDF></x:xmpmeta>")
        );
        let bare = with_factur_x("<rdf:RDF></rdf:RDF>", "xrechnung.xml").unwrap();
        assert_eq!(bare.matches("<pdfaExtension:schemas>").count(), 1);
    }
}
